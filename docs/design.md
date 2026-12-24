# noel design

Status: draft. Last updated 2026-12-15. Companion document: [roadmap.md](roadmap.md).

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
- Emacs features the author doesn't use: `M-x shell`, VC, `M-x man`,
  `M-x grep`, bookmarks, persistent minibuffer history.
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
5. **Keep waits interruptible.** Workers handle visiting files and walking
   projects. Quitting drops the receiver and cancels further work. A blocked
   system call can finish later. Formatting and subprocess waits check
   for quit as well. Local writes and synchronization during save are
   synchronous. The editor serializes writes and verifies file stamps.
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
| `/opt/bin/emacs` | The oracle Emacs (§24.4): the snapshot's commit, built by `just install-emacs` into `/opt/emacs-REV-tsVERSION` and linked with the tree-sitter library noel links: the version in `Cargo.lock`, compiled from the crate's own copy of its source. It loads the grammars as noel compiles them, so the two parse with the same code and the same tables. Every recording comes from it, and the recipes fail if it isn't the pinned commit with that library. To move to a newer commit or a newer tree-sitter, change `third_party/emacs-version.txt` or the crate's version, run `just install-emacs` and re-record. |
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
license header. The vendored tree-sitter grammars (§15.1) are MIT,
Apache-2.0 or ISC and keep their own `LICENSE` files.

**Agent instructions.** `third_party/emacs/` contains `CLAUDE.md` and
`AGENTS.md` written for Emacs contributors. They do not apply to noel. The
top-level `AGENTS.md` must say that `third_party/emacs/` is read-only
reference material.

## 5. Key decisions

| # | Decision | Rationale | Revisit if |
|---|---|---|---|
| D1 | No Emacs Lisp. Commands are Rust; config is TOML. | Elisp compatibility is most of Emacs's size and the reason Remacs stalled. | A real need for user scripting appears; then embed an existing language (e.g. Steel), not elisp. |
| D2 | Terminal only, one frame. | Matches how the author uses Emacs. | Never. |
| D3 | `ropey` 2.x from the `2.x` git branch, pinned in `Cargo.lock`. | Byte-based indexing matches tree-sitter and regex; line-break type is chosen per call. The branch has fixes not yet on crates.io. | 2.x stalls or has a blocking bug. Fallback: ropey 1.6 with `default-features = false`. |
| D4 | Official `tree-sitter` crate, persistent language layers and our own highlighter. | Noel uses Ropey 2, Emacs face precedence and visible-range queries. The layer design borrows the distinction between moved and modified trees from Helix's `tree-house` (§15.3). | A shared library supports our rope and query semantics and reduces maintenance. |
| D5 | Grammars linked statically from crates.io grammar crates, or, where no crate works with tree-sitter 0.27 or noel changes the grammar, vendored as standalone path crates in `third_party/grammars/` and regenerated with a pinned tree-sitter CLI (§15.1). Queries vendored in `runtime/queries/` and compiled in, with a runtime override directory. | One binary; queries can be tuned without rebuilding. | — |
| D6 | `termina` for terminal I/O, behind the `noel-tty` crate. Our own cell grid and diff. No ratatui. | We need precise control of escapes (scroll regions, underline styles, OSC 52, synchronized output). Ratatui's widgets do not fit Emacs's display. | termina is abandoned; switch to crossterm behind the same interface. |
| D7 | One thread owns editor state. Workers use channels. Background parsing shares a bounded pool (§15.3). | Commands and recursive prompts can run synchronously while workers operate on snapshots. | Measurements show that managing threads or concurrent I/O limits interactive performance. |
| D8 | Commands are named Rust functions with doc strings, registered in a table. Keymaps refer to command names. | Gives `M-x`, `C-h k`, aliases, and config-file bindings for free. | — |
| D9 | Prompts run a nested command loop, as Emacs's `read-from-minibuffer` does. | Lets commands be written top to bottom (`let f = ed.read_file_name(..)?`). | — |
| D10 | Formatter output is applied as a minimal diff. | Keeps point, mark, window positions and undo history intact, as `gofmt-before-save` does. | — |
| D11 | Use a PTY for asynchronous output when available, with a pipe fallback (§18). | Tools that line-buffer terminal output show progress promptly. | A process needs interactive input. |
| D12 | MIT license. No Emacs code is copied or translated, including indentation rules. | The author's choice. Emacs is GPL-3.0-or-later, so behavior is matched through tests, not code. | — |
| D13 | The LSP client behaves as eglot does, with xref, flymake, eldoc, refactor.el and `completion-at-point`; its protocol types are noel's own serde structs, in the `noel-lsp` crate (§27). | eglot is the oracle Emacs's client, so it has an observable spec and oracle cases. noel uses a small subset of LSP and passes the rest through as JSON. | A server noel needs requires much more of the protocol; then take the `lsp-types` crate. |

## 6. Dependencies

| Crate | Version | Used for |
|---|---|---|
| `ropey` | git `2.x` (`dd48740`), features `metric_lines_lf`, `metric_chars`, `simd` | Text storage. Add `metric_utf16` with the LSP client (§27.3). |
| `tree-sitter` | 0.27 | Parsing and queries. |
| `streaming-iterator` | 0.1 | Iterating query matches (tree-sitter 0.27 API). |
| `tree-sitter-*` | §15.1 | Grammars. All use `tree-sitter-language` 0.1 and work with tree-sitter 0.27. |
| `tree-sitter-language` | 0.1 | The handle to a vendored grammar (§15.1). |
| `cc` | 1 (build) | Compiling the vendored grammars' parsers. |
| `regex-cursor` | 0.1.5, `default-features = false, features = ["perf-inline"]` | Regex search over rope chunks. |
| `fancy-regex` | 0.21 | Search patterns containing backreferences (§8.6). |
| `fsevent-sys` | 4.1 | LSP watched files on macOS only (§27.11). |
| `termina` | 0.4 | Terminal I/O (`noel-tty` only). |
| `unicode-width`, `unicode-segmentation` | current | Display width, grapheme clusters. |
| `similar` | current | Line diffs for formatter output. |
| `tempfile` | 3 | Exclusive temporary files for precious saves and auto-saves. |
| `sha2` | 0.10 | Stable file names for long or ambiguous paths in the state directory. |
| `slotmap` | current | Generational IDs for buffers, windows, markers. |
| `compact_str` | current | Grapheme storage in screen cells. |
| `anyhow` | current | Internal errors (`CmdError::Internal`). |
| `serde`, `toml` | current | Configuration. |
| `serde_json` | 1 | The LSP protocol (`noel-lsp`, §27.2); oracle recordings. |
| `rustix` | current | `kill(SIGSTOP)` for suspend, process groups, thread CPU time for matching delimiters. |
| `signal-hook` | current | `SIGHUP`, `SIGTERM`, `SIGCONT` delivery as events. |
| `insta`, `proptest` (dev) | current | Snapshot and property tests. |
| `vt100` (dev) | current | Parsing real Emacs output in the terminal oracle (§24.5). |

Considered and rejected: ropey 1.x (char indexing, line-break feature flags
that other crates can change), `tree-house` (needs ropey 1.6),
`tree-sitter-highlight` (needs a contiguous source slice), `ratatui` (D6),
`crossterm` (kept as fallback), `tokio` (§D7).

## 7. Workspace layout

```
noel/
├── Cargo.toml            workspace
├── crates/
│   ├── noel-text/        rope wrapper, positions, markers, undo, Emacs regex, search
│   ├── noel-syntax/      grammars, queries, parsing, highlight spans, indent, structure
│   ├── noel-lsp/         LSP framing, JSON-RPC, protocol types (§27)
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
└── third_party/
    ├── emacs/            read-only reference
    └── grammars/         vendored tree-sitter grammar path crates (§15.1)
```

Dependency direction: `noel` → `noel-tty` → `noel-core` → `noel-syntax` →
`noel-text`. `noel-core` also depends on `noel-lsp`, which depends on no
other noel crate. `noel-core` must never depend on `termina`. `Grid` and
`Key` are defined in `noel-core` and translated by `noel-tty`.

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
  With a prefix, `C-u C-x =` opens character help. It shows the position,
  syntax, buffer and file encodings and terminal representation. Script,
  name and category details currently cover ASCII. The input hints use
  Emacs's notation even though `C-x 8 RET` is not implemented yet.
- A buffer restriction keeps two byte counts, the hidden prefix and
  suffix. Point and edits stay between `point-min` and `point-max`.
  Insertion at either end belongs to the visible text. All windows on
  the buffer share its restriction. Search, motion and redisplay treat
  the accessible ends as buffer ends. Markers, file offsets, syntax
  trees and language servers retain full-buffer coordinates.
- Saving writes the entire file. The formatter and final-newline hook
  run with the restriction lifted, using markers to restore both bounds
  even when formatting fails. Undo refuses changes outside the accessible
  text.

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
    Unchanged { point: usize, inverse: usize }, // undo and redo positions for an unchanged fill
    FirstChange { saved_tick: u64 },       // undoing this clears the modified flag
    Combined { range: Range<usize>, count: usize }, // preceding entries, one edit
}
```

- The command loop adds a `Boundary` before each command that changes the
  buffer.
- **Amalgamation**: consecutive `self-insert-command`s, and consecutive
  `delete-char`/`delete-backward-char`s, share one group of up to 20 commands
  (`amalgamating-undo-limit`). This works by removing the boundary that was
  just added, as `undo-auto-amalgamate` does. A command that breaks the
  line with Emacs's `newline` goes through `self-insert-command`, and
  so amalgamates with itself too: `RET`, `C-j`, `C-o`, `C-M-o`, and
  `M-j` where it is `comment-indent-new-line`.
- **Combined changes**: what `comment-region` and `uncomment-region`
  change is one entry to Emacs (`combine-change-calls`), and a
  `Combined` entry after them here. `undo` strips the point records
  from the top of what it records itself, so that undoing an undo goes
  to the change; the ones in a combined change aren't at the top, and
  stay. So redoing a line commented with `C-x C-;` puts point back on
  the line after it. Region undo takes a combined change only if the
  selection contains its entire range after the edit. Commenting
  includes the last line's terminating newline, while uncommenting
  covers just the supplied range. Undo records the inverse as another
  combined change. The saved-state record stays outside the group so
  a later edit skipped by region undo keeps the buffer modified. Emacs
  can clear the modified flag in this case, suppressing the save prompt.
  `combine-change-calls` is told the region, and a change outside it
  is an error: uncommenting a region that a `/* ... */` comment starts
  in and ends after takes the comment's `*/` away with its `/*`, and
  then ends with `Modifications outside the announced region`.
- **`undo`**: if the previous command was not `undo`, start a new undo
  sequence at the end of the list. Each `undo` applies entries back to the
  next boundary. Applying an entry is a normal `replace`, so it is recorded
  in the list itself, which is what makes "undo the undo" (redo) work after
  any other command breaks the chain. `C-g` breaks the chain too.
  Undoing or redoing a fill that put every line break back in place
  deactivates the mark even though the text tick stays the same.
  Restoring only a saved position during selective undo leaves the
  mark active.
- **`undo-only`** follows the equivalence links past a run of undos to
  find an earlier edit, even after motion breaks the chain. It does this
  once before applying a count, or before building a selective undo list.
- **`undo-redo`** (`C-?`, `C-M-_`): undoes only previous undos. It needs a map
  from undo-generated groups to the groups they undid, like Emacs's
  `undo-equiv-table`.
- **Size limits**: trim the oldest groups, at boundaries only, past
  `undo-limit` (160 000 bytes) or `undo-strong-limit` (240 000).
- Special buffers (`*compilation*`, `*Messages*`, the minibuffer history)
  have undo disabled.
- **Undo within the region** (`undo-in-region`): when `undo` starts with
  an active region or a non-numeric prefix argument (`C-u`, `C-u -`,
  `M--`), noel walks the undo list backwards to build a selective list of
  entries falling within the region, mapping coordinates forward through
  any skipped edits (Emacs's `undo-make-selective-list`), and records
  region-undo groups in the equivalence map so `undo-redo` reports
  `Redo in region`. An empty region (`point == mark`) uses the full undo
  list while keeping region-undo mode, matching Emacs.
  `dabbrev-expand` saves point explicitly before replacing an
  abbreviation. A region starting at the end of the expansion can
  include this position even when it excludes the edit.

### 8.5 Kill-related primitives

`noel-text` gives plain range deletion and extraction. The kill ring and its
append rules belong to `noel-core` (§9.4) because they depend on
`last-command`.

### 8.6 Search and Emacs regex syntax

Search normally runs directly on the rope using `regex-cursor`. A small adapter
implements `regex_cursor::Cursor` over ropey 2's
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
| `\<` `\>` | mode-aware word boundary | Compiled with a buffer-mode `SyntaxTable` probe so `_` and mode-specific word/symbol characters match Emacs's syntax table rather than Rust's fixed `\w`. |
| `\_<` `\_>` | mode-aware symbol boundary | Uses the mode's symbol constituent table (`SyntaxTable` probe). |
| `\b` `\B` | mode-aware word boundary / non-boundary | Uses the mode's word table via `SyntaxTable` probes. |
| `\w` `\W` | `[\p{Alphabetic}\p{M}\p{Nd}]` and its negation | Excludes `_`, like Emacs. |
| `\s-` `\sw` `\s_` `\s.` | whitespace / word / symbol / punctuation classes | Other syntax classes are a translation error in v1. |
| `` \` `` `\'` | `\A` `\z` | |
| `^` `$` | `(?m)^` `(?m)$` | Special only where Emacs treats them as special (start of pattern or after `\(`, `\|`, newline); literal elsewhere. |
| `[[:alpha:]]` etc. | same | Rust's POSIX classes are ASCII-only; Emacs's are Unicode-aware. Translate to `\p{..}` classes. |
| `*?` `+?` `??` | same | |
| `\1`–`\9` | `\1`–`\9` | One digit naming an earlier, closed capturing group. |
| `\=` (point), `\cC` (category) | — | Error. |

Two rules don't fit in the table. Emacs alternation, backslash-pipe, becomes
a bare pipe. Characters that are special in Rust but literal in Emacs
(parentheses, the pipe, braces) are escaped with a backslash.

**Backreferences** select `fancy-regex`. The search skips impossible
starting bytes and tries the remaining positions in search order,
including overlapping matches on a backward search. For a pattern with
a known maximum width it copies blocks of at least 16 KB, extending
each by that width so a match can cross a block boundary. Otherwise it
copies the search range. One extra character on each side supplies the
context for anchors and word boundaries. Mode-specific boundary assertions
use lookaround, leaving group numbers alone. `C-g` can stop the search
between rope chunks and between attempts. If a match exceeds the
engine's backtracking limit, the search returns no match.

**Case folding** follows Emacs: `case-fold-search` is on, and with
`search-upper-case 'not-yanks`, a typed uppercase letter makes the search
case-sensitive (text yanked into isearch doesn't count). Replacement
strings support `\&`, `\N` and `\\`. `\,(...)` and `\?` are errors. With
`case-replace` on, replacing a match that is all caps or capitalized
preserves that case.

The translator is tested against Emacs directly: a corpus of patterns and
texts searched with `re-search-forward` in batch Emacs, generated
patterns (§24.2), and `just regex-fuzz` (§24.9).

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
with each answer's key highlighted. `y` kills, `n` keeps and `s` saves first.
`?` lists the answers in `*Multiple Choice Help*`. `C-h` starts a Help key
sequence. A wrong answer rings the bell, lists the choices and says
`Invalid choice`. Before that, a buffer with
a running process asks `Buffer "*compilation*" has a running process;
kill it? (yes or no) `; killing it sends the process's group `SIGHUP`,
and the process's sentinel still runs when it ends.

`C-x C-b` lists buffers in `*Buffer List*`. A prefix restricts the list to
files. The save and deletion marks are independent. `x` saves marked
buffers before asking about deletion and retains a refused deletion.
`u` clears the marks and moves down, or up with a prefix. `g` rebuilds
the list and clears pending actions. `C-o` previews the file while keeping
the menu selected, `o` selects the other window and `1` buries the menu
and keeps only the selected file's window.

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
- `C-x C-SPC` (also `C-x C-@` on a terminal) rotates the global mark
  ring, skipping dead buffers. Pushing a mark adds it to the global
  ring if its newest entry is in another buffer. Both rings use markers.
- `C-x n n` narrows to the region, `C-x n p` to a page, `C-x n d` to a
  defun, and `C-x n w` widens. Region and page narrowing ask for
  confirmation by default. Page and defun selection start from the
  full buffer. `C-x [` and `C-x ]` move by pages, `C-x C-p` marks one
  and `C-x l` counts its lines. `page-delimiter` defaults to a form
  feed at the start of a line.
- `insert-buffer` copies the accessible part of the source buffer,
  respecting narrowing even when the source is the current buffer.

### 9.6 Registers and rectangles

- `C-x r` registers are shared between buffers for this editor session.
  A position is a marker until the file buffer is killed. Jumping to
  that register then offers to revisit the file at the saved character
  offset. Window and frame registers save the terminal's one window
  tree with markers for each window's point and start.
- `C-x SPC` selects a rectangle between point and mark, measured in
  display columns on logical lines. Each row is edited separately.
  `C-x r k` and `C-x r M-w` save rows for `C-x r y` independently of
  the kill ring. In rectangle mark mode, `C-w` and `M-w` instead put
  the text on the kill ring with the information `C-y` needs to
  insert it as a rectangle.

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
pub struct Keymap {
    map: HashMap<Key, Binding>,
    default: Option<CommandId>,
    remaps: Vec<(CommandId, CommandId)>,
    // ...
}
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

After lookup, the first active map that remaps the command wins.
Remapping happens once. In `sql-mode` a user binding for
`beginning-of-defun` therefore invokes `sql-beginning-of-statement`,
just like `C-M-a`. Key descriptions and command lookups use the same
remapping.

Global bindings are defined in Rust in `keymaps/global.rs`, transcribed from
`lisp/bindings.el` and the other Emacs files that define default keys. Each
binding has a comment naming its Emacs source. User bindings from the config
are applied on top.

## 11. Commands and the command loop

### 11.1 Command registry

```rust
pub struct CommandSpec {
    pub name: &'static str,                 // "kill-line"
    pub doc: &'static str,                  // first line shown by C-h a
    pub args: &'static str,                 // argument list shown by C-h f: "&optional N"
    pub run: fn(&mut Editor, PrefixArg) -> CmdResult,
    pub flags: CmdFlags,                    // KILL, YANK, SHIFT_SELECT, CHANGES, PREFIX,
                                            // KEEP_REGION
}
```

Each module under `commands/` returns its specs, built with the `cmd!` macro,
from a `commands()` function, and `commands::register_all` registers them.
`M-x` completes over command names and aliases. `C-h k`, `C-h f`, `C-h b`,
`C-h w` and `C-h a` are built from the registry. `M-x help` is an alias for
`help-for-help` (`C-h C-h`, `C-h ?`), which lists help commands in
`*Help*`. Commands take `&mut Editor`, which has the helpers for the current
buffer and window, prompts (§11.5), messages and quit checks.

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
queue is empty. An error stops the macro, and the macros it runs in, and so
does the bell, which says
`Keyboard macro terminated by a command ringing the bell`. `C-g` stops a
macro between its commands (§11.6), with `Quit`: one run until an error
(`C-u 0 C-x e`) may never meet one. A macro that runs itself, as one made
of `C-x C-k r` does when applied to lines, ends 100 macros deep with
Emacs's error, `Lisp nesting exceeds ‘max-lisp-eval-depth’`: Emacs gets
about as far.

The macro counter starts at the prefix argument of `C-x (`, or at what
`C-x C-k C-c` (`kmacro-set-counter`) set while no macro was being defined
or run. `C-x C-k C-i` inserts it as `<f3>` does while recording. `C-x C-k r`
(`apply-macro-to-region-lines`) runs the last macro at the start of each
line of the region, and `C-x C-k n` (`kmacro-name-last-macro`) makes it a
command, which keeps a counter of its own.

## 12. Minibuffer and echo area

- **The minibuffer is a buffer** (`BufferKind::Minibuffer`) shown in the
  one-line minibuffer window at the bottom, so every editing command works
  in it. The prompt has the `minibuffer-prompt` face. Character motion
  and `M-<` can enter the read-only prompt. Its position is separate
  from the editable input used for completion and history.
  Word, sexp and list motion scan the prompt and input together.
  A mark in the prompt also has its own position. A kill that crosses
  the boundary copies the selected text to the kill ring and reports
  that it is read-only. The prompt never enters the input's undo list.
  The window grows for long input, as with
  `resize-mini-windows grow-only`.
- **Completion** uses the `basic` and then `partial-completion` styles, so
  `M-x del-bl TAB` completes to `delete-blank-lines`; `emacs22` is optional.
  As Emacs's `completion-category-defaults` has it, buffer names use
  `basic` and then `substring` instead, and project files `substring`.
  On macOS, file and file-buffer completion also accepts a canonically
  equivalent Unicode spelling when the prefix has no literal match and
  the alternative is unambiguous. `C-x b RET` with a typed name follows
  the same rule for the whole name. Non-file buffer names stay distinct.
  - `TAB` completes as much as possible. Completing a unique match shows no
    message.
  - `SPC` in a command prompt completes through the next word separator.
    In a filename it inserts a space.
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
  - `M-v` switches to the completions window, displaying it if needed.
    Point goes to the selected candidate or the first one. `RET` accepts
    the candidate at point. The highlighted name excludes its annotation
    and any space between columns. `C-g` here closes the window and
    restores the active prompt with its input intact.
  - `M-RET` from the minibuffer accepts the name at the completions
    window's point. With a prefix, either choice key inserts the name
    for further editing. Choosing a directory also keeps the prompt open.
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
    start: MarkerId,          // window-start, first character displayed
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

Buffer history belongs to the window. Opening a file in a newly split
window does not add the temporary copy of the original buffer to that
history. Burying the selected buffer removes it from the window's
history and clears forward history.

When the terminal shrinks until the windows don't fit at their minimum
sizes, they shrink to the safe ones, one line and two columns
(`window-safe-min-height`, `window-safe-min-width`), as Emacs's
`resize_frame_windows` has them. When they don't fit at those either,
they keep sizes that reach past the frame, and redisplay shows what fits
of them above the echo area, as a terminal shows what fits of Emacs's.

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
   3. For `C-x 4 b`, prefer an available other window that previously
      displayed the requested buffer. Otherwise prefer a full-width
      window, choosing the least recently used among peers.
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
   `move-to-window-line` use `rows`. A left margin, which flymake's
   indicators use (§27.5), comes before the text and narrows it.
4. **Faces**: collect spans for the window's byte range. Layers, lowest
   first:
   1. `default`;
   2. syntax highlighting (§15.4), then a language server's semantic
      tokens (§27.9);
   3. diagnostics (§27.5);
   4. overlays (compilation error highlight, eglot's symbol highlight,
      trailing whitespace if enabled);
   5. region;
   6. lazy highlight;
   7. isearch's current match;
   8. show-paren.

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
| Hidden text (an outline fold, §15.4) | `...` where it starts, in the face of the character before it. The lines it joins are one visible line for `C-a`, `C-e`, `C-k` and `C-n`. Motion into a fold stops at the edge where point entered. From an edge or inside the fold, point continues in the direction of motion. Thus `C-f` at a folded heading's end goes past the fold and `C-b` from there goes to its start. |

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
  `tty-color-approximate` does. Gray palette entries are candidates only
  for colors close to the gray axis.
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
- `C-M-l` (`reposition-window`) shows the current definition and its
  leading comments. Repeating it can move the code to the top. In text
  without definitions, it puts the current line at the top.
  `M-<home>` and `M-<end>` visit the ends of the other window's buffer.
- `C-l` (`recenter-top-bottom`) cycles through middle, top and bottom. As
  with `recenter-redisplay 'tty`, it also forces a full repaint of the
  terminal.
- `M->` (`end-of-buffer`) with the end of the buffer off screen recenters,
  putting point on the third row from the bottom (`recenter -3`), instead of
  scrolling minimally.
- `C-M-v`/`C-M-S-v` run `C-v`/`M-v` in the other window, with the same
  `scroll-preserve-screen-position` and buffer-edge rules, as the oracle Emacs's
  `scroll-other-window` runs `scroll-up-command`.

In the selected window, `window.start` aligns with a screen row and may
be in the middle of a logical line. Resizing an unselected window keeps
its first visible character even if the line wraps differently. Selecting
it realigns the first row to the new width. Folds and display replacements
can force realignment in either window. Automatic horizontal scrolling
follows point in the selected window only.

To find a row, layout proceeds forward from the start of a logical line
or, in a line longer than `long-line-threshold` (50 000 bytes), the
start of a layout segment.

- In a narrow window the layout threshold is capped at 1,024 rows'
  worth of bytes. Resizing to a few columns can otherwise make redisplay
  build tens of thousands of rows. This cap leaves syntax enabled.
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
| Coding | `-UU` (keyboard and terminal), then `U` for UTF-8 or `-` for undecided coding. Emacs leaves plain ASCII with a detected line ending undecided. Empty files and files without line endings default to UTF-8. |
| End of line | `:` Unix, `\` DOS |
| Modified / read-only | `**`, `--`, `%%`, `%*` |
| Remote | `-` (files are always local) |
| Dedicated | `d` for a dedicated window, such as `*Completions*` |
| Frame | `F1`, with a space before and two after |
| Buffer name | in bold, padded to 12 columns, then three spaces |
| Position | `Top` / `Bot` / `All` / `NN%`; percentages round up. Emacs 31's mode line has no minimum widths, so nothing pads it |
| Line and column | ` (LINE,COL)` in at least 10 columns, column 0-based |
| Mode | `(Text)`, `(Rust)`, with minor-mode lighters such as ` Ovwrt` and ` Def`; `(Compilation:run)` / `(Compilation:exit [2])` for compile buffers |
| Time | 12-hour clock and the one-minute load average (`getloadavg` on macOS, `/proc/loadavg` on Linux), updated every 60 s |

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

When a contiguous block of rows moves vertically (detected by row hashes),
`noel-tty` emits a scroll region (`DECSTBM` plus `SU`/`SD`) to shift the
unchanged rows in place, then repaints only the newly uncovered rows,
resetting the scroll region before writing outside it. This is what
Emacs's terminal redisplay does, and it matters over slow SSH connections.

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
gets without configuration and is likely to use. Tier 3, Dockerfile,
justfile, Protocol Buffers' text format, tree-sitter's queries, Zig,
Kotlin and Swift, has no mode in the author's Emacs: noel adds them, following Emacs's
conventions. Every grammar listed was compiled and test-parsed
against tree-sitter 0.27 (§A).

| Language | Files | Grammar crate | Highlight queries | Indent | Formatter |
|---|---|---|---|---|---|
| Go | `*.go` | `tree-sitter-go` 0.25.0 | noel's own | rules, tabs, 8 | none |
| Go module | `go.mod` | vendored `gomod` | noel's own | rules, tabs | none |
| Go workspace | `go.work` | vendored `gowork` | noel's own | rules, tabs | none |
| TypeScript | `*.ts` | `tree-sitter-typescript` 0.23.2 (`LANGUAGE_TYPESCRIPT`) | noel's own: ECMAScript's, then TypeScript's | rules, 2 | none built in |
| TSX | `*.tsx` | same (`LANGUAGE_TSX`) | noel's own: ECMAScript's, TypeScript's, then JSX's | same | same |
| Rust | `*.rs` | `tree-sitter-rust` 0.24.2 | noel's own | rules, 4 | none (optional `rustfmt`) |
| YAML | `*.yml`, `*.yaml` | `tree-sitter-yaml` 0.7.2 | noel's own | `indent-relative`, as yaml-ts-mode | none |
| JSON | `*.json`, `*.jsonc`, `*.jsonl`, `*.ndjson` | `tree-sitter-json` 0.24.8 | noel's own | rules, 2 | none |
| SQL | `*.sql` | vendored `sql` | grammar's `queries/` | `indent-relative`, as sql-mode | none |
| Protobuf | `*.proto` | `tree-sitter-proto` 0.6.0 | noel's own | `protobuf-ts-mode` rules, 2 | none |
| Terraform/HCL | `*.tf`, `*.tfvars`, `*.hcl`, `*.nomad` | `tree-sitter-hcl` 1.1.0 | **none shipped**; vendor from Helix or write | rules, `terraform fmt`, 2 | none built in |
| Bazel/Starlark | `BUILD`, `BUILD.bazel`, `WORKSPACE`, `MODULE.bazel`, `*.bzl`, `*.bazel`, `*.BUILD`, `*.star`, `BUCK` | `tree-sitter-starlark` 1.3.0 | crate | `indent-relative` | none built in |
| Shell | `*.sh`, `*.bash`, `.bashrc`, `.zshrc` (Bash grammar), shebang | `tree-sitter-bash` 0.25.1 | noel's own | rules, `shfmt`/`sh-mode`, 4 | none |
| Makefile | `Makefile`, `*.mk`, `GNUmakefile` | `tree-sitter-make` 1.1.1 | crate | `TAB` inserts a tab | none |
| Python | `*.py`, shebang | `tree-sitter-python` 0.25.0 | noel's own | Python-style cycling, 4 | none |
| Markdown | `*.md`, `*.markdown`, `*.mdx` | `tree-sitter-md` 0.5.4, block and inline grammars | noel's own, after markdown-ts-mode (§15.4) | none | none |
| TOML | `*.toml`, `Cargo.lock` | `tree-sitter-toml-ng` 0.7.0 | noel's own | `toml-ts-mode` rules, 2 | none |
| C | `*.c`, `*.h` | `tree-sitter-c` 0.24.2 | noel's own | rules, as c-ts-mode, 2 | none |
| C++ | `*.cc`, `*.hh`, `*.cpp`, `*.hpp`, `*.cxx`, `*.hxx`, `*.c++`, `*.h++`, `*.C`, `*.CC`, `*.H`, `*.HH`, `*.ii`, and a `*.h` that reads as C++ | `tree-sitter-cpp` 0.23.4 | noel's own | rules, as c++-ts-mode, 2 | none |
| Java | `*.java` | `tree-sitter-java` 0.23.5 | noel's own | rules, as java-ts-mode, 4 | none |
| CMake | `CMakeLists.txt`, `*.cmake` | `tree-sitter-cmake` 0.7.6 | noel's own | rules, as cmake-ts-mode, 2 | none |
| Lua | `*.lua`, shebang | `tree-sitter-lua` 0.5.0 | noel's own | rules, as lua-ts-mode, 4 | none |
| C# | `*.cs` | `tree-sitter-c-sharp` 0.24.0 | noel's own | rules, as csharp-ts-mode, 4 | none |
| CSS | `*.css` | `tree-sitter-css` 0.25.0 | noel's own | rules, as css-ts-mode, 4 | none |
| HTML | cookie (`html`, `html-ts`) | `tree-sitter-html` 0.23.2 | noel's own | rules, as html-ts-mode, 2 | none |
| MHTML | `*.html`, `*.htm`, `*.shtml`, `*.shtm`, `*.xhtml`, `*.xhtm` (and language suffixes like `*.html.en`); a file of another name that begins as HTML does | `tree-sitter-html` + embedded `javascript`, `jsdoc`, `css` | noel's own | rules, as mhtml-ts-mode, 2 | none |
| JavaScript | `*.js`, `*.mjs`, `*.cjs` | `tree-sitter-javascript` 0.25.0 | noel's own | rules (shared with TypeScript), 4 | none |
| Diff | `*.diff`, `*.patch` | `tree-sitter-diff` 0.1.0 | crate | none | none |
| Dockerfile | `Dockerfile`, `Containerfile`, either followed by `.*`, `*.dockerfile`, `*.Dockerfile` | vendored `dockerfile` | grammar's `queries/` | rules, 4 | none |
| Justfile | `justfile`, `Justfile`, `.justfile`, `*.just`, shebang | vendored `just` | grammar's `queries/just/` | justfile (§15.5), 4 | none |
| Protobuf text format | `*.textproto`, `*.txtpb`, `*.textpb`, `*.pbtxt` | vendored `textproto` | noel's own | rules, `txtpbfmt`, 2, spaces | none |
| Tree-sitter query | `*.scm` under a `queries` directory | `tree-sitter-tsquery` 0.8.0 | noel's own | rules, 2, spaces | none |
| Zig | `*.zig`, `*.zon` | `tree-sitter-zig` 1.1.2 | noel's own | as `zig fmt` (§15.5), 4, spaces | none (`zig fmt --stdin` in a config) |
| Kotlin | `*.kt`, `*.kts`, shebang (`kotlin`, `kscript`) | vendored `kotlin` | noel's own | rules, Kotlin coding conventions, 4, spaces | none (`ktlint`/`ktfmt` in a config) |
| Swift | `*.swift`, `*.swiftinterface`, shebang | `tree-sitter-swift` 0.7.4 | noel's own | rules (§15.5), 4, spaces | none |
| Ruby | `*.rb`, `*.rake`, `*.gemspec`, `Gemfile`, `Rakefile` and related names, shebang | `tree-sitter-ruby` 0.23.1 | noel's own | rules, 2, spaces | none |
| PHP | `*.php`, `*.phtml`, `*.inc` and related names, shebang | `tree-sitter-php` 0.25.2 + vendored `phpdoc` and embedded HTML | noel's own | rules, 4 | none |
| Elixir | `*.ex`, `*.exs`, `*.elixir`, `mix.lock`, shebang | `tree-sitter-elixir` 0.3.5 | noel's own | rules, 2 | none |
| HEEx | `*.heex`, `*.leex`, `*.eex` | `tree-sitter-heex` 0.8.1 | noel's own | rules, 2 | none |
| ERB | `*.erb`, including `*.html.erb` | `tree-sitter-embedded-template` 0.25.0 | noel's own | rules, 2 | none |
| Vue | `*.vue` | `tree-sitter-vue-next` 0.1.0 | noel's own | rules, 2 | none |
| Svelte | `*.svelte` | `tree-sitter-svelte-ng` 1.0.2 | noel's own | rules, 2 | none |
| Nix | `*.nix` | `tree-sitter-nix` 0.3.0 | noel's own | rules, `nixfmt` (RFC 166), 2, spaces | none |
| Dart | `*.dart`, shebang | `tree-sitter-dart` 0.3.0 | noel's own | rules, `dart format`, 2, spaces | none |
| Scala | `*.scala`, `*.sc`, `*.sbt`, shebang | `tree-sitter-scala` 0.26.15 | noel's own | rules, Scala 2 & 3, 2, spaces | none |
| XML | `*.xml`, `*.svg`, `*.xsl`, `*.xslt`, `*.xsd`, `*.plist`, `*.csproj`, `*.fsproj`, `*.vbproj`, `*.props`, `*.targets`, `*.dbk`, `*.docbook`, `*.slnx`, `*.rss`, `*.atom`, `*.wsdl`, `*.rng`, `*.xaml`, `*.pom` | `tree-sitter-xml` 0.7.0 | noel's own | rules, 2, spaces | none |
| GraphQL | `*.graphql`, `*.gql`, `*.graphqls` | `tree-sitter-graphql` 0.3.0 | noel's own | rules, 2, spaces | none |
| SCSS | `*.scss` | `tree-sitter-scss-modern` 0.4.1 | noel's own | rules, 2, spaces | none |
| Astro | `*.astro` | `tree-sitter-astro-next` 0.1.1 + embedded `typescript`, `javascript`, `css`, `scss` | noel's own | rules, 2, spaces | none |
| Prisma | `*.prisma` | `tree-sitter-prisma-io` 1.6.0 | noel's own | rules, 2, spaces | none |
| LaTeX | `*.tex`, `*.TeX`, `*.ltx`, `*.sty`, `*.cls`, `*.clo`, `*.dtx`, `*.ins` | `codebook-tree-sitter-latex` 0.6.1 | noel's own | rules, 2, spaces | none |
| Typst | `*.typ` | `codebook-tree-sitter-typst` 0.12.2 | noel's own | rules, `typstyle`, 2, spaces | none |
| Haskell | `*.hs`, `*.hs-boot`, `*.hsig`, `*.hsc`, shebang | `tree-sitter-haskell` 0.24.1 | noel's own | rules, `ormolu`, 2, spaces | none |
| OCaml | `*.ml`, shebang | `tree-sitter-ocaml` 0.26.0 | noel's own | rules, `ocamlformat`, 2, spaces | none |
| OCaml interface | `*.mli` | `tree-sitter-ocaml` 0.26.0 | shared with OCaml | rules, `ocamlformat`, 2, spaces | none |
| Clojure | `*.clj`, `*.cljs`, `*.cljc`, `*.edn`, `*.bb`, shebang | `tree-sitter-clojure-orchard` 0.2.9 | noel's own | rules, `cljfmt`, 2, spaces | none |
| Erlang | `*.erl`, `*.hrl`, `*.escript`, shebang | `tree-sitter-erlang` 0.23.0 | noel's own | rules, `erlfmt`, 4, spaces | none |
| Gleam | `*.gleam` | `tree-sitter-gleam` 1.0.0 | noel's own | rules, `gleam format`, 2, spaces | none |
| Fish | `*.fish`, shebang | vendored `fish` | noel's own | rules, `fish_indent`, 4, spaces | none |
| Nushell | `*.nu`, shebang | vendored `nu` | noel's own | rules, stdlib, 4, spaces | none |
| Odin | `*.odin` | `tree-sitter-odin` 1.3.0 | noel's own | rules, `odinfmt`, tabs | none |
| GLSL | `*.glsl`, `*.vert`, `*.frag`, `*.geom`, `*.tesc`, `*.tese`, `*.comp`, `*.rgen`, `*.rmiss`, `*.rchit`, `*.rahit`, `*.rint`, `*.rcall`, `*.mesh`, `*.task` | `tree-sitter-glsl` 0.2.0 | noel's own | rules, 4, spaces | none |
| WGSL | `*.wgsl`, `*.wesl` | `tree-sitter-wesl` 0.1.0 | noel's own | rules, 4, spaces | none |
| CUE | `*.cue` | vendored `cue` | noel's own | rules, `cue fmt`, tabs | none |
| Rego | `*.rego` | vendored `rego` | noel's own | rules, `opa fmt`, tabs | none |
| Text | everything else, `COMMIT_EDITMSG` | none | none | indent-relative | none |

Notes:

- **Vendored grammars** live in `third_party/grammars/`, one
  standalone path crate each: upstream's `grammar.js`, scanner, tests
  and queries at a recorded commit, with noel's changes marked `noel:`
  and listed in the directory's `UPSTREAM.md`. `just grammars`
  regenerates the parsers with the tree-sitter CLI pinned in the
  justfile and runs each grammar's tests; each crate's `build.rs`
  compiles its own parser. The grammars and why each is vendored:
  - `gomod`: `tree-sitter-gomod` 1.0.1 depends on tree-sitter 0.20. noel
    adds `godebug`, ends the last line at the end of the file, and parses
    empty blocks (`require ()`), checked against `go mod edit -json`.
  - `gowork`: upstream (`omertuc/tree-sitter-go-work`) has no crate on
    crates.io and predates `toolchain` and `godebug`. noel adds both,
    ends the last line at the end of the file, and parses empty blocks
    (`use ()`, `replace ()`) and quoted paths, checked against
    `go work edit -json`.
  - `cue`: upstream (`eonpatapon/tree-sitter-cue`) publishes no crate on
    crates.io. Unchanged.
  - `dockerfile`: `tree-sitter-dockerfile` 0.2.0 is built for tree-sitter
    0.20. noel splits instructions as BuildKit's parser does (trailing
    spaces, indented instructions, the end of the file, blank lines after
    a continuation) and accepts `ARG` lists, flags without values and
    legacy `ENV name value`. `# escape=` with a backtick isn't supported.
  - `fish`: upstream (`ram02z/tree-sitter-fish`) has no crate on
    crates.io compatible with `tree-sitter-language` 0.1. Unchanged.
  - `just`: `tree-sitter-just` 0.2.0 is older than upstream's grammar
    (`[arg(...)]` attributes). Unchanged.
  - `kotlin`: `tree-sitter-kotlin-ng` 1.1.0 is upstream's last release,
    from before Kotlin 2. noel adds context parameters, `when` guards and
    multi-dollar strings (`$$"..."`), and fixes where statements end
    (`get("/") { ... }` after a `val`), loop bodies on the next line,
    annotations' arguments, `$name` in strings and soft keywords as names.
    All of ktor's and kotlinx.coroutines' 3,735 files parse, 98 of which
    upstream's grammar can't.
  - `nu`: upstream (`nushell/tree-sitter-nu`) publishes no crate on
    crates.io. Unchanged.
  - `phpdoc` has Rust bindings for tree-sitter 0.20. noel builds it
    against the same PHP rules as the main parser and keeps PHPDoc's
    treatment of primitive type names.
  - `rego`: upstream (`FallenAngel97/tree-sitter-rego`) publishes no
    crate on crates.io. Unchanged.
  - `sql`: at the `tree-sitter-sequel` 0.3.11 release, as upstream's
    newer grammar is two and a half times the size for T-SQL. noel adds
    the Postgres and SQLite forms the author's files use (`CHECK` with any
    expression, `COLLATE` and `AUTOINCREMENT` columns, SQLite triggers and
    `INSERT OR IGNORE`) and `ON CONFLICT` targets, checked against
    Postgres's parser and SQLite by `just sql-referee`.
  - `textproto`: upstream publishes no crate, and the one on crates.io
    is another project's copy with syntax of its own. noel parses an
    empty file, `\\` and `\U0010FFFF` in strings, and floats with an
    exponent or an `f` suffix (`1e5`, `1.5f`), all errors upstream, and
    makes the brackets plain tokens, checked against the text format's
    specification. No Emacs mode highlights the format, so the query
    gives the faces json-ts-mode gives the same things; lines are
    indented as txtpbfmt has them, a continued string a level in.
- **Java** is java-ts-mode's, as treesit-auto picks it in the author's
  Emacs, with the grammar it was tested with. The author has no
  formatter for Java, so its indentation follows java-ts-mode's rules
  and c-ts-common's baseline rule, its quirks included (a class's
  members are a level in for each brace around them, a continued
  method call two). A blank line in a parameter list can align with
  a preceding parameter that starts its own line. If there is no
  sibling to align with, explicit indentation and `M-;` report
  `Wrong type argument: integer-or-marker-p, nil`. Electric indentation
  stops quietly. The standalone formatter retains its bracket fallback.
- **C++** is c++-ts-mode's, which treesit-auto picks, on the grammar it
  was tested with. Its file names are those of the oracle Emacs's
  `auto-mode-alist`, and a `*.h` file is C++ rather than C when one of
  its first 50,000 characters' lines starts as C++ does, whatever its
  letters' case, as `c-or-c++-mode` decides it: `using namespace`,
  `namespace ... {`, `class NAME`, a `struct` with a `:` or `final`,
  `template <...>`, or `#include` of `<string>`, `<vector>` and seven
  more of the standard library's headers. A `-*- C++ -*-` cookie says so
  too.
  - Highlighting follows the mode's rules at its default level, in its
    order (§15.4). What a declarator declares is found as the mode
    finds it, through its pointers, references, arrays, functions and
    parentheses, and past a qualified name's scopes, and shows as a
    function's name, a field's or a variable's by what holds it; a
    name with a default value, a range-for's and a structured
    binding's have no face, as there. On 317 files of Envoy's,
    Abseil's and BoringSSL's that parse without errors, every one of
    2,083,503 characters has c++-ts-mode's face.
  - Its indentation is c-ts-mode's rules in the GNU style, then
    c-ts-common's baseline rule, the author having no formatter for
    C++, with what they do to code that isn't written the GNU way:
    what a namespace's braces hold is a level in, and so are a class's
    braces, which a struct's aren't; the lines of a macro's body after
    its first go to column 0; and a raw string's lines are indented as
    code, as nothing keeps a string's lines. Reindenting 312 of those
    files, as they are, with their indentation taken out and with each
    line three columns further in, gives `indent-region`'s output in
    c++-ts-mode on each of the 50,352 lines, and a blank line opened
    after every seventh line gets its column, 9,029 of them. Emacs's
    `indent-region` works out 400 lines at a time before changing
    any, which shows in a block comment, whose lines go by the line
    before; noel's does the same (§15.5).
  - `c-ts-mode-indent-style` names the style, `gnu`, `k&r`, `linux`
    or `bsd`: outside `gnu` a function's label isn't at column 1 but
    lines up with its block, in `linux` at column 0, and in `bsd` a
    block's braces line up with the statement they follow. Each gives
    c++-ts-mode's lines on the same files.
  - The mode's keys are c-ts-base-mode's: `C-c C-q`
    (`c-ts-mode-indent-defun`) reindents the defun around point,
    `C-c .` (`c-ts-mode-set-style`) asks for the buffer's style,
    `C-c C-c` is `comment-region`, and `C-c C-k`
    (`c-ts-mode-toggle-comment-style`) changes between `//` and
    `/* */` comments, the mode line's `C++//` becoming `C++/*`.
  - C is c-ts-mode's in the same ways: the rules, the styles and the
    four keys are the two modes' both, and its mode line says `C/*`,
    or `C//` after `C-c C-k`. Reindenting 101 files of C that parse
    without errors (Envoy's tests in C, and some of Emacs's own
    sources with their tabs expanded) the same three ways gives
    c-ts-mode's output on each of 37,839 lines, in each of the four
    styles.
  - In code that doesn't parse the two differ: noel goes by the
    brackets around a broken line (§15.5). Macros that are no C++
    leave such errors in a quarter of those files.
  - Its lists are c-ts-mode's, a template's arguments, a string and a
    `#if` to its `#endif` among them; its defuns functions, methods
    too, namespaces, typedefs, the preprocessor's definitions, and a
    struct, an enum or a union outside any declaration. A class isn't
    one, as the mode's regexp for it matches nothing. The angle
    brackets of a template's arguments, not of its parameters, are
    brackets to the character scan, and the letters before a string's
    quote (`R"`, `u8"`, `L'`) a symbol of their own, as in the mode's
    syntax table, which knows no raw strings: one with a quote inside
    is one string to noel.
  - Its index is c-ts-mode's: `Enum`, `Struct`, `Union` and `Variable`
    for what is declared outside everything else, a namespace
    included; `Function` for every function defined; and `Class`, each
    class with the functions defined in it.
- **Tree-sitter's queries** are the `*.scm` files under a directory
  named `queries`, however deep, as noel's own are
  (`runtime/queries/go/highlights.scm`) and a grammar's. Emacs opens
  every `*.scm` file as Scheme; noel has no Scheme mode, and any other
  `*.scm` file is text. Lines are indented as noel's own queries are
  written, after Lisp: what a node, a list or a predicate holds is a
  level in from its opening bracket, wherever on the line that is, and
  what a group holds lines up with its first pattern, a column in. A
  comment starts with `;;`, and `;` is one too.
- **CMake** is cmake-ts-mode's, which treesit-auto picks, on the
  grammar's current release rather than the 0.5.0 the mode was tested
  with. Some of what the mode sets up doesn't reach that grammar, and
  noel follows what the oracle shows with it:
  - No face for a condition's operators (`AND`, `STREQUAL`), a
    `foreach`'s keywords (`IN LISTS`), or `block` and `endblock`.
  - Its indentation rules reach a block's commands, a command's
    arguments on lines of their own, and what closes them. A line they
    don't reach is left alone, and point with it: a command outside any
    block, a comment that starts a `while`, a `macro` or a `block`, and
    an argument with text before a variable or an escape
    (`-DX=${x}`), for which treesit finds no node that starts the line.
  - It names no lists or sexps, so sexp, list and paren motion is the
    character scan's, with `$` an expression prefix; defuns are
    functions and macros, treesit's.

  Reindenting the 71 CMake files of llama.cpp, speedb and five more
  checkouts, as they are, with their indentation taken out and with
  each line three columns further in, gives `indent-region`'s output
  in cmake-ts-mode on each of the 18,450 lines, and a blank line
  opened after each of the files' 6,149 lines gets its column.
- **Lua** is lua-ts-mode's, which treesit-auto picks, on the
  grammar's current release rather than the 0.3.0 the mode names,
  which crates.io doesn't have. It parses Lua 5.5, whose `global`
  declarations were errors to the releases before, and the mode's
  rules, which name the grammar's kinds, reach them as they reach
  `local` ones. They don't know the word itself: `global` has no
  face, as a keyword or as the name of a variable or of a field
  between a table's braces, where it is the keyword's token to the
  grammar; after a dot it is a name like any other. A script whose
  `#!` line names `lua` itself is Lua too, the one name Emacs's
  `interpreter-mode-alist` has.
  - Highlighting follows the mode's rules at its default level, in its
    order (§15.4): a comment's dashes, however many, in the delimiter
    face; the standard library's names wherever they are names, a
    field's too; a declaration with an attribute (`x <const>`) and a
    label constants; the names functions are declared with or assigned
    to; and what is assigned to or declared. Calls, properties,
    operators and escapes are past that level. On 2,094 files of
    Neovim, awesome, LuaRocks, Penlight, lazy.nvim and Lua's own tests
    that parse without errors, all but one written to have one, every
    one of 13,314,497 characters has lua-ts-mode's face.
  - Its indentation is the mode's rules, then c-ts-common's baseline
    rule, with their quirks (§15.5): what a function passed as an
    argument holds is a level in from the `function` keyword, wherever
    on the line that is; a comment outside every statement stays where
    it is; an argument that starts with `a.b` lines up with its call;
    and a line that starts with `end` goes a level out for each `end`
    on it after the first, in a name or a comment too, which left of
    column 0 is Emacs's error, `Wrong type argument: wholenump, -4`,
    and noel's. `lua-ts-indent-continuation-lines` is a setting, as
    there. Reindenting 719 of those files, as they are, with their
    indentation taken out and with each line three columns further in,
    gives `indent-region`'s output in lua-ts-mode on each of the
    595,314 lines. In the standalone formatter test, 33,097 of
    33,293 blank lines opened after every seventh line get the mode's
    column. The formatter aligns the rest with the previous argument.
  - Interactive indentation follows the recovered tree. On a blank
    argument or parameter line without a sibling to align to, `TAB`
    can report the mode's missing-node error. Electric `RET` stops
    silently there. While typing a block at the end of the buffer,
    `RET` immediately after self-insertion uses the open keyword or
    bracket to indent both sides of the break (§15.5).
  - Its lists are what `function`, a loop's keyword or `if` opens and
    `end` closes, as well as tables, parameters, arguments and
    parentheses; its defuns functions, the ones that are values too;
    its sentences statements, a table's fields and whole comments.
    lua-ts-mode's syntax table knows no long brackets: to its
    character scan a `[[ ]]` string is two lists and a `--[[ ]]`
    comment ends with its first line. noel knows both for what they
    are in moving over sexps (§15.6), and follows the mode where a
    command asks whether point is in a comment: `M-q`, `M-;` and
    `M-j` on a long comment's later lines, or in a long string, do
    what they do in code.
  - Its index is the mode's: `Requires`, each call of `require`, by
    the name it is assigned to or the string it names; `Variables`,
    each `local` declaration, by its first name; and the functions
    that have a name, a table's fields that are functions among them.
  - `lua-language-server` or `lua-lsp`, as eglot lists them. The
    mode's commands for an inferior Lua (`C-c C-n`, `C-c C-c`,
    `C-c C-l`, `C-c C-r`) aren't there, noel having no comint; nor its
    luacheck backend for flymake, which noel has for language servers
    alone; nor `lua-ts-auto-close-block-comments`, which is
    electric-pair-mode's.
- **C#** is csharp-ts-mode's, which treesit-auto picks, on the
  grammar's current release rather than the 0.23.1 the mode names: of
  the 4,389 files of the nine projects below, 318 have an error to
  that release and 113 to this one. The mode asks the grammar which
  kinds it has before it names them, so its rules reach either, and
  noel's are written for this one's.
  - Highlighting follows the mode's rules at its default level
    (§15.4). Some of them override what is there, and rank first:
    the preprocessor's lines, literals, escapes, attributes, keywords
    and comments. The others take a node only when none of it has a
    face yet, the whole of it or nothing (`.unfaced`), in the mode's
    order: names in expressions, strings, types, and what
    declarations name. So a name counts as a variable in most places
    only if it starts with a small letter and has a second character;
    a string with an escape in it has the string face on its quotes
    alone; and a nullable type whose name has a face already has none
    on its `?`. What a `#if` tests has a face only when it is one
    name, and then `#if` has one too; an `#else` is in the
    preprocessor's face with all it holds. An attribute's face is
    `csharp-ts-mode-attribute-face`, which inherits
    `font-lock-property-use-face`, the one noel shows. Calls outside
    member accesses, brackets and delimiters are past that level. On
    4,276 files of AutoMapper, Dapper, Humanizer, MediatR,
    Newtonsoft.Json, Noda Time, Polly, Serilog and System.CommandLine
    that parse without errors, every one of 17,538,533 characters has
    csharp-ts-mode's face. That is the mode with tree-sitter 0.22. It
    learns which field has a method's return type by asking whether a
    query that names the `type` field is valid, and the library the
    oracle links now (§4) says it is, for a field a method never has.
    The mode then names the wrong field, and a return type that is a
    name or a generic name (`Member Find()`, `Task<int> SaveAsync()`)
    has no face; noel gives it the type's, as before.
  - Its indentation is the mode's rules in its order (§15.5), each a
    level in from the line its parent starts on, or in its column:
    what braces hold, arguments on lines of their own, what follows
    `=`, a member access continued on a new line; an initializer's
    braces line up with the `new`, and what follows an operator with
    its expression. The preprocessor's lines are indented as the code
    around them, and what a `#if` holds lines up with it. Many of the
    mode's rules name kinds another grammar has, and a line none
    reaches is left as it is, point too: a parameter after the first
    on a line of its own, the braces of a `foreach`'s, a `catch`'s, a
    `finally`'s and a `lock`'s block (what they hold is a level in
    from wherever the brace is), a property's accessors, a base on a
    line of its own, what an `#else` holds, and the lines of a
    verbatim or a raw string. Reindenting 2,133 of those files, as
    they are, with their indentation taken out and with each line
    three columns further in, gives `indent-region`'s output in
    csharp-ts-mode on each of the 751,608 lines, and each of the
    42,214 blank lines opened after every seventh line gets its
    column.
  - While a class or a method is being typed, with its braces open,
    the grammar gives an error the mode's rules reach little of, a
    new line and the line `RET` ends alike. There noel goes by the
    brackets open around the line, as in broken code elsewhere
    (§15.5).
  - Its lists are the mode's: braces, parentheses and brackets of
    every kind, type arguments and parameters between `<` and `>`,
    and an interpolated string with its interpolations. Its defuns
    are every kind with `declaration` in its name, a field's and a
    variable's too; its sentences statements, members and `using`
    lines; a comment is text. The mode's syntax table is CC Mode's
    with `@` a symbol's character: the `@` and `$` before a string's
    quote are a symbol of their own, and the string starts at the
    quote. That table knows no verbatim or raw strings: to its
    character scan a backslash before a verbatim string's closing
    quote escapes it, a doubled quote ends one string and starts
    another, a raw string's first two quotes are an empty string, and
    a string inside an interpolation ends the one around it. noel
    reads each as the grammar does (§15.6).
  - Its index is the mode's: `Class`, `Interface`, `Enum`, `Record`,
    `Struct` and `Method`, each by its name, a class that holds
    others a submenu of them.
  - `omnisharp -lsp`, `OmniSharp -lsp` or `csharp-ls`, as eglot lists
    them. csharp-mode.el's rules for `msbuild`'s, `xbuild`'s and
    `dotnet`'s messages in compilation output aren't there: noel has
    the rules for the author's tools (§18). Nor is csharp-mode
    itself, CC Mode's, which the author's Emacs doesn't use.
- **Zig** has no mode in Emacs, nor a package in the author's, so the
  mode is noel's own, set up as rust-ts-mode is: its faces for the same
  things, treesit's motion over what brackets enclose, defuns that are
  functions, tests and the declarations of containers
  (`const T = struct { ... };`), nested ones too, and an index of
  those. It is named `zig-ts-mode`, the name eglot's table has beside
  zig-mode's, with `zls` for its server. A `*.zon` file is a Zig value
  and opens in the mode too, though the grammar, which takes a file for
  a container's members, ends it with an error. The grammar parses Zig
  as of 0.16; 0.17's inline assembly with its clobbers in `.{ ... }`,
  and `async` as a name, are errors to it. Lines are indented as
  `zig fmt` indents them (§15.5).
- **Kotlin** has no built-in mode in Emacs, so the mode is noel's own,
  named `kotlin-ts-mode` (the name eglot's table has beside
  `kotlin-mode`) with `kotlin-language-server` as its server, on
  the vendored grammar (§15.1; `*.kt`, `*.kts` including Gradle Kotlin
  DSL, and `kotlin`/`kscript` shebangs).
  - Highlighting: a ranked query of noel's own with KDoc (`/** ... */`),
    nested block comments, annotations (`@file:...`, `@Deprecated`),
    declarations, labels, numbers, and modifier keywords strictly within
    modifier nodes so soft keywords used as names (`data`, `value`) stay
    variable names. String template expressions (`${...}` and `$name`,
    and `$$name` in a `$$"..."` string) are highlighted as code.
    `break`/`continue` parse as identifiers (highlighted by name).
  - Indentation: rule table following the official Kotlin coding
    conventions (4 spaces, no tabs; matching `ktlint` and `ktfmt
    --kotlinlang-style`), covering owned bodies whose `{` ends a
    continued header or supertype list, `where` clauses, property
    accessors (`get`/`set`), `when` arms, trailing lambdas and `.kts`
    DSL blocks, fluent call chains, non-compounding binary/elvis
    continuations (aligned only inside a condition's parentheses),
    comments between clauses with the clause after them,
    `Comments::Stars` for KDoc/block comments, and kept multiline raw
    strings (`"""..."""`). A primary constructor on a line of its own
    lines up with the class.
  - Motion and index: treesit motion over brackets, generic `<...>` type
    parameters/arguments, strings, `${...}` interpolations, backtick
    identifiers as single atoms, `@` as expression prefix for
    annotations and labels, defuns for classes/objects/functions/type
    aliases/constructors/`init`, statements/declarations as sentences,
    and an index under `Class`, `Interface`, `Enum`, `Object`, `Type`
    and `Function` (with receiver types for extension functions).
  - Comments and filling follow `c-ts-common` (`//` and `/* */` / KDoc
    `M-j`, `M-q` filling and defun reindent, `M-{`/`M-}` comment
    paragraphs). Compilation output parses Emacs's built-in
    `gradle-kotlin` and `gradle-kotlin-legacy` patterns (§18).
- **Swift** has no mode in Emacs, so the mode (`swift-ts-mode`, mode
  name `Swift`) is noel's own on `tree-sitter-swift` 0.7.4. It opens
  `*.swift`, `*.swiftinterface` and `#!/usr/bin/env swift` scripts,
  highlights with a ranked query of noel's own (including `///` and
  `/** ... */` doc comments, nested `/* ... */` block comments, raw
  strings, regex literals, code inside `\(...)` and `\#(...)`
  interpolations, `@` attributes and `#` directives/macros), indents
  with 4 spaces in Xcode / Swift.org style (`switch`-aligned `case` and
  `default` labels and the comments before them, unindented `#if`
  bodies, aligned `@` attribute stacks, chained calls and trailing
  closures, and a `->` starting a line a level in, as swift-format has
  it), pairs generic `< >`
  brackets alongside `()[]{}` in structural motion, indexes `Class`,
  `Struct`, `Enum`, `Actor`, `Extension`, `Protocol`, `Func`
  (including `init`/`init?`/`init!`, `deinit`, `subscript` and macros)
  and `Typealias` for imenu, uses `c-ts-common` comment/paragraph/fill
  rules (`M-;`, `C-x C-;`, `M-j`, `M-q`), and configures
  `sourcekit-lsp` for `eglot`.
- **Ruby, PHP, Elixir and HEEx** have tree-sitter modes, also available
  in Markdown fences. Ruby's imenu qualifies instance methods with
  `#` and singleton methods with `.`. Definition motion goes by methods.
  In Elixir the grammar parses definitions as calls, so imenu and motion
  inspect the call target. A guard is part of the function head.
  HEEx indexes tags, components and slots.
  - In HEEx, `M-;` uses HTML comments even with point inside an Elixir
    expression. The opening and closing directives of a block share
    an Elixir tree, so a command can move from `do` to `end` across
    the intervening markup.
  - PHP parses the text between PHP sections as HTML. The HTML, script
    and style trees use the original buffer coordinates and exclude PHP
    islands, even inside scripts. The mode line follows point through
    `PHP`, `PHP+HTML`, `PHP+HTML+JS` and `PHP+HTML+CSS`.
  - Highlighting parses visible PHPDoc comments, HEEx expressions and
    Elixir's `~H` sigils separately. An expression in a `~H` template
    gets Elixir faces. In HEEx files the editor parses script and style
    bodies as JavaScript and CSS, even when their braces look like
    Elixir expressions. Their trees drive highlighting, indentation,
    structural motion and imenu.
  - Indentation follows the enclosing block, clause, bracket pair or
    tag, with fallbacks for unfinished constructs. Error recovery and
    motion in partially edited
    templates can differ from Emacs.
- **ERB, Vue and Svelte** use the same page parser infrastructure as
  PHP and MHTML. Their mode names are `ERB`, `Vue` and `Svelte`.
  All three are available in Markdown fences. The pinned Emacs has
  no built-in modes for them, so headless tests cover their editing
  behavior.
  - ERB treats content between directives as HTML. Ruby directives
    share a Ruby parser so a block can span several tags. Indentation
    follows the deeper of the enclosing HTML and Ruby blocks.
  - Vue and Svelte parse scripts as JavaScript or, with `lang="ts"`
    or `lang="typescript"`, TypeScript. Styles use CSS, or SCSS when
    `lang="scss"`. The editor
    parses visible template expressions separately for highlighting
    and the expression at point for indentation and structural motion.
    In an inline expression `M-;` uses a JavaScript block comment.
    ERB directives use a line comment and move the closing delimiter
    to the next line if necessary.
  - With Vue language tools 3, noel starts `tsserver` on `PATH` with
    `@vue/typescript-plugin` alongside the Vue language server. Both
    receive unsaved edits. The plugin answers Vue's `tsserver/request`
    notifications, adds diagnostics and supplies hover, completion
    and definition results when Vue has none. Without TypeScript,
    Vue gets empty replies so markup requests can still complete.
  - Imenu groups markup, scripts and styles by language. Ruby, HTML,
    script and style parsers use the original buffer's byte offsets.
- **Nix, Dart and Scala** (`nix-ts-mode`, `dart-ts-mode`, `scala-ts-mode`;
  mode names `Nix`, `Dart` and `Scala`) have no built-in modes in the
  pinned Emacs, so headless tests and real-source corpora cover them. Each
  has its own 2-space rule table (`indent/nix.rs` in `nixfmt` RFC 166 style,
  checked on `home-manager` and `nixfmt` — 99.99% of 115,302 lines
  unchanged across 1,424 modules and 99.0% on `nixfmt`'s fixtures;
  `indent/dart.rs` in `dart format` tall style with 4-space continuations,
  checked on `dart_style` — 99.88% of 21,969 lines unchanged across 77
  files — and `dart_http`, 96.63% across 253 files; `indent/scala.rs` for
  Scala 2 braced blocks, Scala 3 indentation syntax and ScalaDoc `/**`
  alignment, checked on `scala-cli` — 98.70% of 48,326 lines unchanged
  across 614 files, 99.6% outside `// format: off` files — and `scalafmt`,
  91.98% across 100 files where 4-space `defnSite` parameter lists account
  for nearly all differences), ranked highlight queries with string
  interpolation highlighting (also in Markdown fences: `nix`, `nixos`,
  `dart`, `scala`, `scala3`, `sbt`), structural motion, imenu, compilation
  error patterns (`nix`, `dart-analyze`, `scala3`, `sbt`), and optional
  real-formatter and LSP smoke tests. Dart and Scala reuse `c-ts-common`
  comment, paragraph and filling behavior; Nix uses `# ` (recognizing `/*`
  block comments) with plain filling.
- **XML/SVG, GraphQL, SCSS, Astro, Prisma, LaTeX and Typst**
  (`xml-ts-mode`, `graphql-ts-mode`, `scss-ts-mode`, `astro-ts-mode`,
  `prisma-ts-mode`, `latex-ts-mode`, `typst-ts-mode`; mode names `XML`,
  `GraphQL`, `SCSS`, `Astro`, `Prisma`, `LaTeX`, `Typst`) have no
  built-in tree-sitter modes in the pinned Emacs, so headless tests and
  real-source corpora cover them. Each has ranked highlight queries (also
  in Markdown fences), 2-space rule-based indentation (checked line by
  line on `feathericons/feather` for XML/SVG, 100.00% of 287 lines;
  `graphql-js` and `apollo-rs` for GraphQL, 99.55% of 19,587 lines;
  `twbs/bootstrap` for SCSS, 99.86% of 13,588 lines; `withastro/starlight`
  for Astro, 98.04% of 3,161 lines; `prisma/prisma-examples` for Prisma,
  100.00% of 1,913 lines; `kks32/phd-thesis-template` for LaTeX, 94.21%
  of 6,754 lines; and `typstyle` snapshots for Typst, 99.18% of 24,734
  lines), structural motion, imenu, compilation error patterns
  (`typst-header`, `typst`, `prisma`, `sass`, `astro-check`), and
  language server selection.
  - **SCSS** reuses `css-ts-mode-map` (`C-c C-f` `css-cycle-color-format`),
    inline CSS color swatches (`css-fontify-colors`), CSS/SCSS block
    filling with `//` line-comment filling fallback, and `<style lang="scss">`
    embedding in Astro, Vue, Svelte and HEEx.
  - **Astro** uses the page parser infrastructure to embed TypeScript in
    `---` frontmatter, TypeScript or JavaScript in `<script>` blocks and
    inline `{...}` expressions, and CSS or SCSS in `<style>` blocks, with
    `mhtml-ts-mode-map` (`M-q` switching between HTML filling and embedded
    code/style filling, `C-c C-f` color cycling, and aggregated imenu).
  - **LaTeX** and **Typst** keep `M-q` bound to `fill-paragraph` like
    other document modes; Typst `C-M-a`/`C-M-h` includes the leading `#`
    of `#let`/`#show`/`#set` definitions.
- **Haskell, OCaml (`.ml` and `.mli`), Clojure, Erlang and Gleam**
  (`haskell-ts-mode`, `ocaml-ts-mode`, `ocaml-interface-ts-mode`,
  `clojure-ts-mode`, `erlang-ts-mode`, `gleam-ts-mode`; mode names
  `Haskell`, `OCaml`, `OCaml[MLI]`, `Clojure`, `Erlang`, `Gleam`) have no
  built-in tree-sitter modes in the pinned Emacs, so headless tests and
  real-source corpora cover them. Each has ranked highlight queries (also
  in Markdown fences), dedicated rule-based indentation (checked line by
  line on `gleam-lang/stdlib` for Gleam, 100.00% of 9,210 lines;
  `WhatsApp/erlfmt` for Erlang, 99.85% of 3,405 lines;
  `weavejester/cljfmt` for Clojure, 99.67% of 5,174 lines;
  `ocaml-ppx/ocamlformat` for OCaml, 95.59% of 16,094 `.ml` lines and
  98.58% of 1,832 `.mli` lines; and `tweag/ormolu` for Haskell, 96.23% of
  10,564 lines), structural motion (with `{- -}` and `(* *)` block
  comments, Clojure `\(` and Erlang `$(` character literals as string
  atoms, and `n.is_named()` guards against keyword-named nodes), imenu
  (including Erlang `name/arity`), compilation error patterns
  (`gleam-header`, `gleam`, `ocaml`, `clojure`, with GHC and `erlc`
  handled by `gnu`), and language server selection (`hls`/`static-ls`,
  `ocamllsp` shared across `.ml` and `.mli`, `clojure-lsp`,
  `elp`/`erlang_ls`, `gleam lsp`).
- **Fish, Nushell, Odin, GLSL, WGSL, CUE and Rego** (`fish-ts-mode`,
  `nu-ts-mode`, `odin-ts-mode`, `glsl-ts-mode`, `wgsl-ts-mode`,
  `cue-ts-mode`, `rego-ts-mode`; mode names `Fish`, `Nushell`, `Odin`,
  `GLSL`, `WGSL`, `CUE`, `Rego`) likewise have no built-in tree-sitter
  modes in the pinned Emacs and are covered by headless tests and
  real-source corpora. WGSL uses `tree-sitter-wesl` so both WGSL 1.0
  (`const`, `alias`) and WESL/Bevy `#import` extensions parse cleanly;
  Odin, CUE and Rego default to tab indentation matching `odinfmt`,
  `cue fmt` and `opa fmt`, while Fish, Nushell, GLSL and WGSL use
  4-space indentation. Each has ranked highlight queries (and Markdown
  fences), dedicated rule-based indentation (checked on
  `fish-shell/fish-shell` `share/functions`, 99.54% of 10,286 lines,
  with unclosed block recovery while typing before `end`;
  `odin-lang/Odin` `core/`, 99.26% of 9,656 lines; `cue-lang/cue`
  `cue fmt` golden tests, 98.91% of 1,469 lines; `StyraInc/regal`
  `bundle/regal`, 98.51% of 31,802 lines; `SaschaWillems/Vulkan`
  shaders, 98.08% of 780 lines; `gfx-rs/wgpu` shaders, 95.51% of 2,069
  lines and 98.42% on its 4-space subset; and `nushell/nushell`
  `nu-std`, 94.79% of 2,593 lines), comments, filling, structural motion,
  imenu, compilation error patterns (`odin`, `fish`, `nu`, `glslang`,
  `wgsl-header`, `wgsl`, `cue`, plus `gnu` for `opa check`), and
  language server selection (`fish-lsp start`, `nu --lsp`, `ols`,
  `glsl_analyzer`, `wgsl-analyzer`, `cue lsp`/`cuelsp`,
  `regal language-server`/`regols`).
- **Web modes (`css-ts-mode`, `html-ts-mode`, `mhtml-ts-mode`)** follow
  the oracle Emacs's three built-in tree-sitter web modes on
  `tree-sitter-css` 0.25.0 and `tree-sitter-html` 0.23.2:
  - **CSS** (`css-ts-mode`, mode name `CSS`) uses `css-selector` and
    `css-property` faces plus inline color swatches (RGB background with
    contrasting foreground, toggled by `css-fontify-colors`) for CSS
    named colors, `#rgb`/`#rgba`/`#rrggbb`/`#rrggbbaa`, `rgb()`/`rgba()`
    and `hsl()`/`hsla()`. A swatch's color is the one Emacs computes,
    which rounds `rgb()`'s percentages to the nearest even and cuts
    `hsl()`'s down, so `hsl(120, 100%, 25%)` is `#007f00`. `C-c C-f` runs
    `css-cycle-color-format`, cycling named color -> hex ->
    `rgb()`/`rgba()` -> named or hex:
    - The color is found as Emacs finds it: a name that point is at the
      start of, or else the word before point, wherever that is; a hex
      color at point, or else the sexp before it; an `rgb()` that point
      is in or beside. So `C-c C-f` after `red;` or on the line below it
      converts `red`.
    - An `rgb()`/`rgba()` is replaced whole, as in `css-mode`, where
      Emacs's `css-ts-mode` kills two sexps and leaves `, g, b)` behind.
    - A hex color becomes the `rgb()` of its own digits. Emacs asks the
      display for the color, and a terminal answers with the nearest one
      it has.

    `M-q` reindents rule sets or fills `/* ... */` comments. `M-x
    fill-paragraph` (`css-fill-paragraph`) fills the comment on point's
    line, or lays out the innermost bracket around point, or else the
    next one opened on point's line: each declaration of a `{ ... }`
    block on a line of its own, a comment after it staying beside it.
    In a `calc(...)` or a selector's brackets that changes nothing, and
    in a string the paragraph is filled as text. An unfinished block
    or a missing opening bracket can signal an error. Comment filling
    narrows to the comment, so the first line starts at the opening
    slash, even after indentation or code. The delimiters count as
    words. A closing `*/` that no longer fits goes on the next line.
    Lines following an ordinary `/* ` opener get three leading spaces.
    Lines containing only `/*`, `*/` or `*` separate paragraphs.

    `}` and `;` are electric. A declaration's value on a line of
    its own is generally one level in from the declaration. As in
    css-ts-mode, a dimension such as `10px` can stay where it is.
    The first leaf starts at the unit, leaving no node at the start
    of the number. Interactive indentation follows the recovered
    tree in a broken selector or media query. While typing a block
    at the end of the buffer, noel still indents by its open braces
    (§15.5 and `tests/oracle/known-divergences.txt`).
    `vscode-css-language-server --stdio` or `css-languageserver
    --stdio` is the LSP server.
  - **HTML** (`html-ts-mode`, mode name `HTML`) highlights tags,
    attributes, quoted values, doctypes and comments, indents elements
    and multi-line tags by 2 (`html-ts-indent-offset`), and uses HTML
    `<!-- ... -->` comments with `sgml-comment-indent`. Of the keys
    its map inherits from `sgml-mode-map` it has two, and none of the
    tag commands (`C-c C-t` and the rest):
    - `/` is `sgml-slash`, which inserts as `insert-char` does: each
      one is undone on its own, Overwrite mode doesn't replace with it,
      and a count below one inserts nothing and isn't an error. noel
      doesn't blink the `/` of an SGML short tag (`<a/text/`) that it
      would close.
    - A character from 128 to 255 is `sgml-maybe-name-self`, which
      inserts it once whatever the prefix argument
      (`sgml-name-8bit-mode`, which would insert its entity, isn't in
      noel).

    It has the paragraphs and sentences html-mode sets up:
    - A line that begins with a tag starts a paragraph, and separates
      two if the tag ends its line; the tag may run over several lines,
      and then its later lines are text like any other.
    - A sentence ends at `.`, `?` or `!`, then any of `]"'”)}`, then any
      tags (`sentence-end-base`), and at a full-width `。．？！` with or
      without a space after it.

    A comment is text to a scan (`C-M-f`, `C-M-n`, `C-M-u`, `C-M-d`,
    `C-M-t`), as in sgml-mode, which has `parse-sexp-ignore-comments`
    off: the scan goes through the comment, into the tags and brackets
    in it, and only the comment's `<` and its last `>` are no brackets,
    being its delimiters. Quotes there, and in an element's text in
    html-ts-mode, are as each mode's `syntax-propertize` leaves them:
    - In html-ts-mode a quote and the next one like it are a string
      when no other quote or angle bracket is between the two, and
      punctuation otherwise.
    - In mhtml-ts-mode a quote in a comment and the next one like it
      are a string whatever is between them, a quote with none after
      it starts a string with no end, and an element's text has
      text-mode's syntax, with no strings.

    In html-ts-mode a damaged tag can have only an error node.
    The character scan still pairs its angle brackets and attribute
    quotes. From inside a value, the scan pairs quotes from point,
    even across attributes. For example, scanning backward just
    after `"a"b"` reaches the quote before `b`. A declaration can
    still behave as a string after an edit breaks its name. Inside
    an HTML comment, the opening angle of `<!` or `<?` can stop a
    scan without opening a list.
    An orphan closing tag can be a list, and a split comment
    closer can end a comment. A stray `>` in text is punctuation.
    That distinction also determines the space left by `M-^`.
    When `M-=` counts a region starting inside a tag, its closing
    angle can acquire punctuation syntax during the narrowed scan.
    This affects subsequent motion until the next edit.

    When `M-q` joins lines, the order of deleting the newline and
    trimming blanks matters to point and mark during undo and redo.
    A stray second `>` after an end tag can interrupt a sentence
    ending, leaving a single space where two would otherwise go.
    Indenting an empty region leaves the line alone.

    `M-;` on a line that has a comment moves a comment alone on its
    line to column 0, which is all `sgml-comment-indent` says, in a
    script or a style of mhtml-ts-mode too, and leaves point after
    `<!--` and its blanks: the starter isn't one that repeats
    (`<!---`). A comment after an element on its line is past the end
    of that defun to `C-M-e`, and inside what `C-M-h` marks.

    It drops unbalanced `<`..`</` paren matches
    (`html-ts-mode--show-paren-data`). Like Emacs's `html-ts-mode`, it
    registers no `auto-mode-alist` entries; HTML files open in
    `mhtml-ts-mode`, and `html-ts-mode` is selected explicitly or via a
    `-*- mode: html -*-` cookie.
  - **MHTML** (`mhtml-ts-mode`, dynamic mode name `HTML+`, `HTML+CSS`,
    `HTML+JS`) embeds the CSS parser on `<style>` `raw_text` and the
    JavaScript (plus JSDoc) parser on `<script>` `raw_text`: one tree for
    all of a page's scripts and one for its styles, as Emacs has one
    parser with a range for each element (§15.3). Highlighting, CSS
    color swatches (`mhtml-ts-mode-css-fontify-colors`), structure motion
    across multi-parser overlays, aggregated imenu (`Html`,
    `Javascript`, `Css`), dynamic comments (`M-;`, `C-x C-;`, `M-j`),
    `C-c C-f` color cycling, and `M-q`
    (`mhtml-ts-mode--switch-fill-defun`) all dispatch by the embedded
    language at point.
    - Indentation: a block's top-level lines go by
      `mhtml-ts-mode-tag-relative-indent` (`t`/`nil`/`ignore`) and
      `mhtml-ts-js-css-indent-offset`, and the lines below them are
      indented as a CSS or a JavaScript buffer's are (§15.5), by those
      languages' `indent-offset`s (`[language.css]` and
      `[language.javascript]`; Emacs's `css-indent-offset` and
      `js-indent-level`). With point in the end tag, a line shared
      with top-level code uses the HTML margin. A split opening
      tag can leave an earlier single-line tag as the anchor.
    - When `M-=` counts a region inside a script or style, the
      narrowed parse of that fragment can affect the next `C-M-t`.
      The next edit or region indentation clears the restriction.
      Redisplay always uses the full page.
    - Word motion and dynamic abbreviation use the syntax at each
      position. A JavaScript regular expression counts as punctuation.
      When marking a definition, a leading comment can retain the
      syntax of a previously scanned block even if an edit changed
      its closing tag. Noel remembers the unchanged prefix of the
      last raw text block scanned.
    - Explicit `M-q` in a script or style uses the embedded language
      to decide between reindenting a definition and filling text.
      Filling initially uses HTML paragraphs. It can join code onto
      a comment line, changing the program. Undo restores the original
      lines. A comment command in a script installs JavaScript's
      comment filling for the buffer.
    - `M-j` breaks a line as `comment-indent-new-line` does, wherever
      point is: a comment with an end (`<!-- -->`, `/* */`) goes on to
      the next line, indented as the mode indents it, or under the
      start of its line in a script; a `//` comment is ended and begun
      again, under itself if it is alone on its line and at column 0 if
      it follows code (`sgml-comment-indent`, in html-ts-mode too). Once
      a comment command (`M-;`, `C-x C-;`, `M-j` in a comment) has run
      with point in a script, `M-j` anywhere in the buffer breaks the
      line as it does in a JavaScript file: Emacs's comment setup in a
      script is c-ts-common's, which sets the buffer's
      `comment-line-break-function`, and nothing sets it back. That
      setup also changes paragraph boundaries. Noel tracks the
      comment syntax when filling markup beside an embedded block
      and preserves the code inside it.
    - A closing bracket typed with none to match it is "Mismatched
      parentheses" in any of the three languages, the search being over
      the text before point and its trees alone, as in the other
      tree-sitter modes.

    Both `html-ts-mode` and `mhtml-ts-mode` use
    `vscode-html-language-server --stdio` or `html-languageserver
    --stdio` with language id `html`.
  - Markdown's `html_block` / `html_tag` nodes and `css` / `html` fenced
    code blocks also use the HTML and CSS grammars and queries. Emacs's
    markdown-ts-mode has, besides, an HTML parser that reads the whole
    buffer once the grammar is installed, so a `<` anywhere starts a tag
    to it: the `<Duration, Error>` of a Rust fence, C's `<stdio.h>`, an
    autolink's `https`. noel has HTML only where Markdown does.
  - Commenting a line in a mode whose comments have an end (`/* */`,
    `<!-- -->`) quotes the markers within it as `comment-quote-nested`
    does, with a backslash after each one's first character (`/\*`,
    `<\!--`), whatever backslashes are there already; uncommenting takes
    one away. So the two undo each other. Only the backslashes are
    inserted and deleted, so the mark and the other markers in the
    line stay at their characters.
- **Language detection order**, as the oracle Emacs's `set-auto-mode` has it:
  1. a `-*- mode: NAME -*-` cookie on the first line;
  2. a `#!` interpreter line (so `x.py` starting with `#!/bin/bash` is a
     shell script);
  3. file-name patterns, last match wins, as in `auto-mode-alist`,
     among them HTML's with a language suffix (`*.html.en`);
  4. for a name that no pattern claims, the text's first 4000
     characters, as `magic-fallback-mode-alist` has it: `mhtml-ts-mode`
     for a file that begins with `<html`, or with `<!DOCTYPE html`, each
     after an XML declaration, comments and blank space (`README`,
     `page.bak`, `a.tmpl`).
     - Emacs's patterns claim many names that noel has no language for
       (`*.txt`, `*.xml`, `*.org`, `*.svg`, `*.conf` and more),
       and those files are in their own modes there whatever they begin
       with. noel has a list of them (`OTHER_MODES`), each checked with
       the oracle, and they are text.
- **Mode names** in the mode line are those of the author's Emacs modes,
  the tree-sitter ones among them (`Go`, `Go Mod`, `Go Work`, `Rust`, `TypeScript`,
  `TypeScript[TSX]`, `JavaScript`, `JSON`, `YAML`, `TOML`, `Bash`, `C/*`,
  `C++//`, `Java`, `CMake`, `Lua`, `Ruby`, `PHP`, `Elixir`, `HEEx`, `C#`, `CSS`, `HTML`, `HTML+`/`HTML+CSS`/`HTML+JS`, `Protocol-Buffers`, `Bazel`) and, for tier 2, of Emacs's
  built-in ones (`GNUmakefile`, `Python`). Tier 3's are `Dockerfile`, as
  Emacs's `dockerfile-ts-mode` has it, `Just`, `Text-Proto`,
  `TS-Query`, `Zig`, `Kotlin` and `Swift`.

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
  - For a single ASCII letter inserted or deleted between letters in a
    Rust or Go identifier, comment or string token, the edited tree is
    already current if the token keeps its kind. A possible keyword or
    primitive type still gets a parse.
  - In Markdown, inserting or deleting an ASCII letter beside a word
    inside fenced code can leave the block grammar unchanged. The
    language inside the fence still sees the edit. The change log
    identifies single-letter edits even after a deletion.
- External scanners for HTML and Ruby classify letters with libc.
  Use a UTF-8 locale on the parsing thread for the duration of each
  tree-sitter call, including embedded trees and background work.
  Restore the previous locale on return. If none of the supported
  UTF-8 locales is installed, keep the thread's existing locale.
- Each parse checks its time budget at the progress callback and every
  32 input reads, including repeated scans inside a token. The first
  parse gets 500 ms. After an edit, files over 1 MiB get 1 ms. Rust, Go,
  JavaScript, TypeScript, TSX, C and C++ files from 64 KiB through 1 MiB
  get 200 µs. Other edits get 50 ms.
  - When a C or C++ buffer has at least 64 KiB and its translation unit
    has at least 1,024 children, redisplay sends reparses directly to
    the worker pool. Walking that many siblings can exceed the budget
    between parser checkpoints. Syntax-sensitive commands still have
    the usual foreground budget for decisions such as indentation.
  - If it runs out, keep the edited old tree, which stays positionally
    valid, and highlight with it.
  - A worker takes an O(1) rope clone and resumes a suspended parse.
    If a scanner stopped on an input read, discard the partial result
    and restart from the edited old tree. When the worker finishes,
    apply any edits made since the snapshot to its tree and use that
    tree for the next incremental parse.
  - The first background parse starts one worker. When other buffers
    have work ready, grow the shared pool up to four threads, leaving
    one CPU for the editor when possible. A buffer has at most one
    running and one queued snapshot. Another edit replaces the queued
    snapshot in place. Visible buffers have priority, with one dispatch
    in four reserved for waiting hidden buffers.
  - Cancel superseded work at parser checkpoints. Once a replacement
    runs, let it finish while the change log can still bring its result
    up to date. This lets parsing progress during continuous typing.
    Dropping a buffer cancels its work and removes any queued snapshot.
  - In Go, Rust, JavaScript, TypeScript and TSX a new closing delimiter
    at the start of a line may be missing from the edited tree. While a
    worker runs, indentation gives the surrounding top-level item a fresh
    parse with a 1 ms budget. On timeout the line keeps its indentation.
- Files larger than `syntax-max-file-size` (default 5 MB), or with lines
  over `long-line-threshold`, are not parsed.
- An `mhtml-ts-mode` buffer has two more trees, one of the JavaScript in
  all its `<script>` elements and one of the CSS in its `<style>`s, each
  parsed with those elements' text for its included ranges.
  - They are parsed with the HTML tree, within the same budget, and a
    parse that runs out goes to the worker with it.
  - After an edit only the elements in the HTML tree's changed ranges
    are looked for again, and each tree is parsed incrementally from
    its old one, so typing in a page with a long script costs what it
    costs in a JavaScript file.
  - Highlighting, indentation, structure and the index read those
    trees and never parse.
- The host's query selects each visible embedded language and range.
  Keep up to 128 recently used trees per buffer covering at most 2 MiB
  of source in total. This bounds the input retained by the cache,
  while actual tree memory varies by grammar. Move a tree after edits
  before it and reuse it when the range and grammar still match.
  Reparse a changed layer incrementally when next requested. Rebuild
  after a change crosses a delimiter or the edit log loses history.
  Nested layers can include SQL inside a Markdown code fence. Motion
  and indentation can also use the cached trees.
- The text of one node parsed on its own as it is drawn (Markdown's
  inline text, HTML and fenced code, a JavaScript doc comment, or SQL
  in a string) has 50 ms. On Linux and macOS, ranges up to 4 KiB
  use the editor thread's CPU time, so a scheduling delay cannot
  cause a short line to lose its formatting on the next redisplay.
  Longer ranges and other platforms use elapsed time.
  - A parse that runs out leaves the text without that grammar's faces,
    and is not tried again until the text changes.
  - `tree-sitter-md`'s inline grammar takes time quadratic in the length
    of a run of emphasis marks: 0.7 s for a line of 7,000 `_`s, and in
    Emacs as long at every change.

### 15.4 Highlighting

For each window, run the highlight query over the window's byte range (set
with `QueryCursor::set_byte_range`), reading text from the rope, and produce
`(range, face)` spans. The window reuses its spans while the visible
range, buffer, syntax and query generations, theme and highlighting
setting stay the same.

For built-in item-local queries in Rust, Go, JavaScript, TypeScript,
TSX, C and C++, the buffer also keeps one recent viewport of unresolved
spans. Scrolling or typing can reuse complete items whose syntax nodes
and source bytes are unchanged, shifting their spans to new offsets.
Check the preceding text for SQL language markers and invalidate the
spans on a query change. Partial items, parser errors and custom
queries go through the regular highlighter. Limit the snapshot to
64 KiB of visible source plus lookbehind, 256 items and 4,096 spans.

On source files with at least 256 children, these built-in queries
start at each visible item. Overrides still run from the root so
they can match the file itself or several items together.

One other case needs a smaller query root. At each node it visits,
tree-sitter's cursor looks through the siblings after it for a named
one, so a node with a long run of children that aren't named, a hundred
thousand `{` that are an error to the parser, takes it time by the
square of their number. Where a node on the way to the window's text
has a thousand such children in a row, the query runs from each of its
children there by itself, and a pattern that reaches from that node
into its children finds nothing.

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
TypeScript, TSX, JavaScript, YAML, TOML, shell, go.mod, go.work, Protobuf, C, Java,
CMake, Lua, C# and Python, and Markdown below) have a query of noel's own, written against the
grammar's node types to give the faces the oracle shows, and their
captures name a rank and a face, `@r1.font-lock-keyword-face`, rather
than the table's names. A character shows the face of the lowest rank over
it, and of the outermost node within a rank, so a JSON key's face hides
the escapes in it (`crates/noel-syntax/src/ranked.rs`). They use the
faces of Emacs's tree-sitter modes too: `font-lock-property-use-face`,
`font-lock-bracket-face`, `font-lock-delimiter-face` and the rest.

**SQL in strings** uses the SQL grammar and highlight query on the
literal's contents in Go, Rust, JavaScript, TypeScript, TSX, Python,
Ruby, PHP and Elixir.
A `sql` tag, a preceding `/* sql */` or `/* language=SQL */` comment,
or a leading `-- sql` in the string selects it explicitly. noel also
recognizes common statements such as `SELECT … FROM`, `INSERT INTO` and
`CREATE TABLE` in the first 512 bytes. Only text with the host string
face gets the SQL faces. Quotes, escapes and interpolation expressions
keep their host highlighting. The injection affects display only.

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
`sh`, `yml`), `zig` for noel's own Zig mode, `kotlin`/`kt`/`kts` for
Kotlin, and `swift` for Swift. Where markdown-ts-mode's features differ
from the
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
| `TAB`, `S-TAB`, `RET`, `S-RET` at a pipe table | `TAB` and `S-TAB` move to the next or previous cell and realign each column to its widest cell, using the delimiter row for justification. `RET` and `S-RET` move between rows at the same column. Going past the last row adds one (`C-u` copies it). Text immediately following a table counts as a row even without a pipe, so `RET` there adds a row after the text. |
| At a pipe table: `M-RET`, `M-S-<up>`, `M-S-<down>`, `M-<up>`, `M-<down>` | insert a row below or above (a `.` in its first cell, as the grammar needs), delete one, move one past its neighbor |
| At a pipe table: `M-S-<right>`, `M-S-<left>`, `M-<left>`, `M-<right>` | insert a column to the left, delete one, move one past its neighbor |
| At a pipe table: `C-c C-c`, `C-c C-t a`, `C-c C-t t`; `C-c C-, t` anywhere | align the table, set a column's alignment, transpose the table; insert a 3×3 table |
| `RET`, `C-j`, `M-RET`, `M-q` in a code block's code | markdown-ts-code-block-in-context-mode's: a plain newline, and `M-q` leaves the code alone, as the oracle Emacs's run in the block's language does; with a region `M-q` fills the region (§15.6) |
| `M-.` in a fenced code block | look up a definition in the block's language |

The table bindings belong to `markdown-ts-in-table-mode`. After each
command, point's position determines whether they apply to the next
key. A buffer opened with point in a table starts with the ordinary
Markdown bindings. Alignment and transposition track unchanged text
to preserve point and mark. Large rewrites can exhaust the comparison
budget and replace the remaining changed span as a unit.

For `M-.`, a running language server for the block's language in this
project gets the block as a temporary document. noel closes it after
the request and maps locations in it back to the Markdown buffer,
including the server's choice of column units. `M-,` goes back as usual.

`markdown-ts-table-convert-csv-region` and
`markdown-ts-table-convert-tsv-region` append a table from the active
region with generated column names. One `C-u` takes headings from the
first line, two replace the region, and three do both.
`markdown-ts-table-export-table-csv` and
`markdown-ts-table-export-table-tsv` write the table to the read-only
`*markdown-ts-table-export*` buffer and display it with a prefix
argument. The names without `csv` or `tsv` use CSV.

`markdown-ts-view-mode` adds a missing final newline at the accessible
end of the buffer, preserves narrowing, makes the buffer read-only and
hides markup. Use `n` and `p` for headings, `u` for the
parent, `b` and `f` for siblings and `TAB` to fold a section.
`markdown-ts-mode` restores the editing keys and visible markup. As
in Emacs, the read-only flag stays set until toggled with `C-x C-q`.

Markdown commands find the node at a position as Emacs's
`treesit-node-at` does, so the empty line after a heading counts as
part of the heading. Comments are HTML comments, and `M-g i` lists
the ATX headings and the code blocks with a description after their
language.

For `C-M-t`, a local parser covers the start of its range up to
but excluding its end. A tag in a paragraph can supply a named HTML
node, then the inline tree can supply a link or emphasis, and finally
the block tree can supply a heading, paragraph or list. Code in a
recognized fence uses its language's parser before the block parser.
Each search uses the existing time limit for embedded text (§15.3).
Ordinary expression motion pairs individual backquotes across lines.
The third backquote of an opening fence starts a string. Inside it
`C-M-d` reports a string context and an opening parenthesis in column
zero does not start a definition. After a command error the next
command can start inside folded text.

A recognized fenced language gives Markdown tree-sitter indentation.
`C-M-\` uses the language's rules inside the fence and keeps the
indentation of surrounding prose. Without such a fence, Markdown uses
text indentation. Table alignment updates padding in separate edits
so the mark can follow the same cell. The mode also checks the row
after motions, which can report an error in a malformed table.

### 15.5 Indentation

`TAB` runs `indent-for-tab-command` (with `tab-always-indent t`):

- with an active region, indent every line in it;
- otherwise indent the current line, and if point was in the indentation,
  move it to the first non-blank character;
- for a cycling language (below), repeated `TAB` moves the line to the next
  candidate column, wrapping around;
- in a Makefile without an active region, `TAB` inserts a tab (`insert-tab`);
- with a prefix argument, the rest of the expression that starts on the
  line moves by as much as the line did.

`RET` inserts a newline and indents the new line (`electric-indent-mode`).
Where the Emacs mode's indentation function can reindent (go-mode and
its go-dot-mod-mode, rust-mode, js-mode, typescript-mode, json-ts-mode,
cmake-ts-mode, lua-ts-mode, csharp-ts-mode, sh-mode, protobuf-ts-mode,
hcl-mode and terraform-mode), `RET` first reindents the line it
ends; python-mode and CC Mode set `electric-indent-inhibit`, and the
others use `indent-relative`, so they don't. `C-j` inserts a newline without
indenting. Typing one of the language's electric characters reindents the
line. They are those of the author's Emacs modes: `}`, `)` and `:` in Go;
`}` in Rust; `{}():;,` in JavaScript, JSON, Java and C#; `{}[]` in HCL and
Terraform; `{}();,` in Zig; `{}()[]:;,` in Kotlin; `{}():;,#` in Swift;
CC Mode's electric keys `{}():;,` in C and C++ (and `#`). Protobuf
only has electric newline. In Python, as python-mode's own hook has it, only a colon ending
a line that starts with `else`, `elif`, `except` or `finally` reindents
it, and indenting such a line says which block it closes
(`Closes if x:`). Python mode infers the indentation offset from
the first suite when the buffer is first parsed. Editing that suite
leaves the offset alone. A language-specific user setting, a project
setting or a buffer-local override takes precedence. In the indentation
`DEL` moves to an enclosing level. Elsewhere a numeric prefix counts
characters without saving them on the kill ring. A tab can be deleted
one column at a time.

Interactive shell indentation uses the surrounding keywords, operators
and comments when a line break leaves an incomplete command, test,
case pattern or function header. The end of a `case` arm can return
to the pattern column even if a string in the arm spans several lines.
Even when an edit leaves `do` without a loop header, it can indent
the next comment one level.
A heredoc keeps its text through the exact closing word. The following
command can inherit the indentation of the line with the redirect.
For a bare variable in `<<$word`, Emacs's editing commands can treat
the following lines as shell code, including for comments and filling.
These rules apply during editing. The standalone formatter is unchanged.

In CMake a continuation can still use the command's
indentation while its arguments are incomplete. In HCL and Terraform,
rebuilding a line's indentation deletes back from the first nonblank
character. Undo can return point there even when the column did not
change.

In TSX, splitting a tag aligns attributes with the opening tag and
splitting JSX content follows the containing element or expression.
PHP chooses an indentation rule from the immediate syntactic context.
This distinguishes a parameter list, the body of a function, a
short array and markup between PHP sections. In Ruby a split call,
parameter list or block can supply the indentation before the enclosing
method does. Indentation preserves text inside heredocs. An empty
region leaves the current line alone in all three modes.

`C-M-\` (`indent-region`) indents each non-empty line in the region and
says `Indenting region...done` (CC Mode uses `Indenting region... done`,
Protobuf's tree-sitter indenter is silent). With
a numeric argument, it indents each line to that column. A cycling line
already at one of its candidates keeps it: python-mode would
move it to their deepest level, into the block above, which changes the
program. Inside a Python signature's parameter list a hanging indent
cannot change block structure, so the normal indentation applies there.
In Python, the lines python-mode's `indent-region` skips are left
alone too: those after a blank or comment line, and those that start,
close or end a block. In the tree-sitter modes whose `indent-region` is
treesit's (all but bash-ts-mode, python-ts-mode and those with no rules),
a line of only spaces and tabs is left as it is, as there.

The edit is the one the Emacs mode makes: go-mode and CC Mode replace the
whole indentation when its column is wrong; the others use
`indent-line-to`, which keeps the whitespace that doesn't have to change.
Where a tab reaches past the new column, blanks up to the column go in
before it and it is deleted (`move-to-column`), so point after the tab,
which `indent-region` keeps by a marker, ends after the blanks.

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
   Emacs (§4), and tuned until the round-trip tests (§24.6) pass. Java's
   has java-ts-mode's rules, checked against it line by line, as Java
   has no formatter here (§15.1), and so is CMake's against
   cmake-ts-mode, whose table leaves the lines no rule reaches alone,
   and C++'s against c++-ts-mode, and Lua's against lua-ts-mode, and
   C#'s against csharp-ts-mode, whose table leaves lines alone as
   CMake's does. Kotlin's and Swift's, noel's own, are checked line by
   line against projects formatted in the styles they follow: ktor and
   kotlinx.coroutines (the official Kotlin conventions), and swift-nio
   and swift-argument-parser (swift-format).
   Java's, C++'s and Lua's end with
   c-ts-common's baseline rule, which lines a line up with a sibling
   on the line before, with what a list holds, or a level in from the
   first node around it that starts its line. treesit's
   `indent-region` works out 400 lines before it changes any, so a
   rule that goes by another line's column sees the one it had before
   the batch: C++'s for a block comment's lines does. noel indents a
   line at a time and remembers those columns, except in
   `mhtml-ts-mode`, where it works a batch out first as Emacs does: a
   change in a `<script>` has the HTML grammar read the whole element
   again, which for each line of a long one would take minutes. Past
   its first batch Emacs indents a long `<script>`'s lines from where
   they were and not from their tag, and there noel goes on as it
   began.
   Standalone formatting follows the formatters' conventions for the
   shape of the code and uses the modes' configurable offsets (such as
   JavaScript's `js-indent-level` of 4). Where no
   formatter has a shape the mode's stands: in JavaScript a function's
   or a statement's block whose `{` starts a line stays at the
   statement's column, and so does a `switch`'s, as in `js-ts-mode`.
   In JavaScript and TypeScript, as in both their modes, a `catch` or
   a `finally` that starts a line stays where it is, and a block whose
   `{` ends a later line of its function's parameters or its
   statement's condition is a level in from the line the function or
   the statement starts on. A class's `{` on a line of its own is at
   the class's column, where Prettier puts it after an `extends` on a
   line of its own; the modes leave it wherever it is.
   `RET` in the middle of a statement makes lines that no formatter
   leaves, and the same rule decides each of them:
   - These start a line in no formatter's output, the modes have no
     rule for them, and they stay where they are, which after `RET`
     is where the line was broken: a function's or a method's name,
     its type parameters, its parameters and its return type; a type
     after its `:`; the arguments of a call or a `new`, and a tagged
     template's string; a subscript's `[`; what follows `import` or
     `export`, their names, `* as name`, `from` and source, what an
     `export default` exports, and a comment between any of them; an
     interface's or an enum's `{`; in TypeScript, whose mode has no
     rule for it, a function's or a method's `{`; and in JavaScript
     the first name after `const` or `var`, which typescript-ts-mode
     has a level in.
   - Standalone formatting puts a leading `;` before an expression
     at the statement's column (`;[1, 2].forEach(f)`). Interactive
     TypeScript indents the semicolon one extra level when it ends a
     declaration, including a semicolon on its own line. Interactive
     JavaScript leaves the leading semicolon where it was typed.
   - Standalone formatting indents a declaration's later names, a
     value after its `=`, a member chain's `.`, an arrow function's
     body and a union's types after a `:` or an `=` one level from
     the statement. In interactive JavaScript a split initializer or
     arrow body aligns with the declared name or property. A second
     name after a comma stays where it is. Interactive TypeScript
     leaves a value after `=` and a union's types where they are.
   - Standalone formatting lines up a class, its `export` or a method
     with the decorators before it. Both modes leave a class after
     a decorator where it is. TypeScript aligns a method with its
     decorators. JavaScript leaves the indentation after a decorator
     alone.
   - Standalone formatting and typescript-ts-mode put a top-level
     line at column zero. In js-ts-mode the first token anchors the
     other top-level lines, even when the file starts with a comment.

   Interactive Rust indentation follows rust-ts-mode on the current
   tree. Closing delimiters align with their enclosing line, top-level
   items start at the margin and unmatched rules leave a line alone.
   When typing a newline at the end of a buffer, the formatter's
   rules still supply indentation for the unfinished expression.

   The standalone Go and Rust tables work as follows.
   Each has a rule for every line its formatter starts and for every
   line its mode has a rule for, and a line with neither stays where
   it is, as in the mode:
   - gofmt keeps a line break only in some places, and joins the
     lines around any other. It keeps one after an operator, after
     the `=` or `:=` of an assignment, after a comma between
     expressions, parameters or the names of a declaration, after the
     `.` of a package's type, and after the bracket that opens a list.
     The line after is a level in from the line its statement or its
     list starts on, but for the later names of a field, or of a spec
     in a `var (` or `const (` group, which line up with the first.
     go-ts-mode has rules for the lists and for `:=`, and leaves the
     other lines where they are (`known-divergences.txt`).
   - These gofmt joins to the line before, or can't read, and
     go-ts-mode has no rule for them, so they stay where they are: a
     function's name, its type parameters' `[` and its parameters'
     `(`; a parameter's or a variable's type; what follows `if`,
     `for`, `go`, `defer` or a unary operator; an operator, a `=` or
     a `;` that starts a line; the second name of a `range` and the
     `range` itself; the value of a `const` or a `var` after its `=`;
     a single type argument, an index, and a map's key type.
   - rustfmt starts a line with the items of any list, with a `where`
     clause's predicates, with the value after a `=`, a field's `:`,
     a `for`'s `in` or a match arm's `=>` where that is too long for
     its line, and with what continues the line before: a binary
     operator, a chain's `.`, a let chain's `&&`, a match guard's
     `if`, an `impl`'s `for`, `as`, a bound's `+`, a range's `..`, an
     index's `[`. Each is a level in from the line its statement or
     its list starts on. A signature's `->` and `where`, a body's `{`
     and the `>` that closes type arguments or parameters line up
     with the line their item starts on. rust-ts-mode has a rule for
     the bracketed lists, blocks, `let`, binary operators and chains,
     a level in, which is for that `>` too; it leaves the rest where
     it is.
   - These rustfmt never starts a line with, and rust-ts-mode has no
     rule for them, so they stay where they are: a function's name
     and its parameters' `(`; a parameter's `:` and its type; a
     return type after its `->`; a call's arguments; a macro's `!` and
     its arguments; a statement's `;`; a match arm's `=>` and the `,`
     after it; a path's `::` and what follows one; a closure's body.

   The modes' rules name a parent by a regexp, so rust-ts-mode's
   `arguments` is for a type's arguments too, its `block` for a
   `match`'s, and go-ts-mode's `var_declaration` for `:=`; the tables
   name each kind. What a formatter starts a line with was counted,
   not recalled. The tables' last rule used to be for anything at
   all, a level in; reindenting 470,094 lines of Go 1.26's standard
   library and 1.79 million lines of rustfmt's output, the author's
   and 39 crates', changes no line now that it didn't change then,
   and leaves right 16 lines of later names that rule had a level too
   far in.

   In TypeScript, interactive indentation uses the nearest enclosing
   block that starts a line for statements and the parent's line for
   continuations in declarations and argument lists. A populated line
   with no matching rule keeps its indentation and point.

   While editing incomplete Go, C, C++, C#, Java, JavaScript and
   TypeScript, the editor applies the mode's rules to the recovered
   tree. An opening parenthesis alone needn't make the next line a
   continuation. In Go the first statement starts the grammar's
   `statement_list` and takes the block's indentation. Interactive
   indentation leaves later statements where they are, as in
   `go-ts-mode`. The standalone Go rules still follow gofmt.
   When a new C# declaration at the end of the buffer has no block
   node yet, its braces can still supply indentation. A stray
   operator after a complete declaration supplies no such anchor.
   In C, a missing alignment anchor stops electric
   indentation quietly. An explicit indentation command reports the
   error and leaves the current batch untouched.
   The standalone formatter retains its bracket-based fallback.

   In `mhtml-ts-mode`, embedded JavaScript and CSS use the mode's
   interactive rules under the top-level column chosen in §15.1.
   A continued variable initializer, including a split member chain,
   aligns with the variable name. A block beside the opening script
   tag can lack a standalone parent to use as an anchor.
2. **Generic nesting**: indent is the indentation of the line where the
   innermost enclosing bracket node starts, plus `indent-offset`. A line
   that starts with a closing bracket lines up with the opening line.
   Retained as the fallback for syntax errors and for non-recipe Makefile
   lines in the standalone formatter. Interactive Makefile editing
   inserts a literal tab on `TAB` and reindents to the left margin.
   Bash, HCL/Terraform, Protobuf, TOML, Dockerfile, `go.mod`,
   `go.work` and TextProto each have dedicated rule tables checked
   against real-world corpora (`mkinitcpio` 99.30%, `terraform-aws-eks`
   100.00%, `hashicorp/hcl` 100.00%, `bufbuild/protovalidate` 99.94%,
   `taplo` manifests 100.00% on 2-space files, `docker-library/golang`
   100.00% and `docker-library/python` 99.92%, `golang/tools` `go.mod`
   100.00%, and `protocolbuffers/txtpbfmt` golden outputs 100.00%).
   The TOML corpus measures the standalone formatter. During editing,
   TOML leaves table and key indentation alone. Arrays, arrays of
   tables and strings can indent continuations by `indent-offset`,
   and a closing square bracket aligns with its opening line.
   In a Dockerfile, continuations align with the first argument or
   shell command, and JSON array elements align just inside the opening
   bracket. In `go.mod` and in `use` and `replace` blocks in `go.work`,
   entries indent one level under their directive and the closing
   parenthesis aligns with the directive. The editor also checks for
   an open directive while a block is incomplete. These modes
   preserve indentation on unmatched lines. Their corpus
   checks use the standalone formatter.
   Elixir aligns pipelines to their first expression and indents
   clause bodies under their arrows. Inside a run of literal text,
   an unindented continuation follows the line where that run started.
   Escapes and interpolations split runs. Indenting a region can also
   move a closing heredoc delimiter. As in Emacs, splitting or
   reindenting a string can change the whitespace in its value.
   The editor uses `IndentOptions::for_mode`. In Protobuf it indents
   direct body members one level and aligns closing tokens with their
   parents. Split fields and unmatched lines keep their indentation.
   `IndentOptions::new` retains the `buf format` conventions used for
   the corpus checks.
3. **Cycling** (Python): compute a list of plausible
   columns, best first. For Python-style languages: one level deeper after
   a line ending in `:`, then the previous line's indentation, then each
   enclosing block's level. Lines starting with `return`, `pass`, `break`,
   `continue` or `raise` dedent the line after them. Repeated `TAB` cycles
   through the list, as `python-mode` does. At the end of Python
   indentation, `DEL` dedents to the nearest smaller candidate, or to
   the left margin if there is none. The syntax library also provides
   these candidates for Starlark. In the editor `bazel-mode` uses
   `indent-relative` for `TAB`, `RET` and region indentation. YAML uses
   `indent-relative` too. Region indentation in YAML reports progress
   and can move nested keys to column zero, as in `yaml-ts-mode`.
4. **Justfile**: a recipe's lines are shell, or another language after a
   shebang, so `TAB` leaves them where they are. A new line after a
   recipe's header goes one level in, and one after a line of the recipe
   lines up with it. Everything else is at column 0.
5. **Zig**: `zig fmt`'s own way, which no table of anchors gives.
   `zig fmt` opens a scope for each construct that may indent what is
   in it (a block, a list, the right side of `=` or of an operator, a
   chain of field accesses, a body with no braces), and a line break
   indents only the innermost scope open where it falls, once. A line
   is as many levels in as scopes around it have had a line break of
   their own, so the list below is one level in, not two: the
   operator's scope has ended where the list starts.

   ```zig
   log.info("{s}: " ++
       "{d}", .{
       name,
       count,
   });
   ```

   noel counts the same scopes over tree-sitter-zig's nodes
   (`crates/noel-syntax/src/indent/zig.rs`), with the renderer's
   special cases: an operator after a `=` that has had its line break
   indents no further, a chain indents once, what follows a multiline
   string is a level out, and the brace of a body on a line of its own
   indents nothing. The count starts at the statement, container
   member or switch case around the line, whose own line is taken as
   it is. Code that doesn't parse goes by its brackets, as elsewhere,
   but only where the error is in that statement or member: one
   further up the file changes nothing. Reindenting every line of
   TigerBeetle's source (282 files, 142,703 lines, formatted by
   `zig fmt` 0.16) changes one line, which 0.17 changes the same way,
   and of the 288,873 lines of 0.17's standard library outside files
   with inline assembly or `zig fmt: off`, none.
6. **None**: text mode uses `indent-relative`.

With a zero count, electric `RET` moves to the beginning of the
current line and reindents both sides of the existing line break.
It inserts no newline.

Lines inside multi-line strings and comments keep their indentation,
except the `*` lines of a block comment. For language-specific rules
on interactive editing of incomplete code, see §15.1. The standalone
formatter generally uses the brackets around the line to recover
when parsing fails, unless the tree's only errors come after
the line (a block being typed, closed by the parser with a missing
bracket). A line that starts with a closing bracket goes by the open
bracket of its kind, whatever is still open inside that one: a `}`
after a call whose `)` isn't typed yet lines up with the line of its
`{`. Lua's blocks have keywords for brackets, and an unfinished one
is an error holding its tokens: a line in or straight after such an
error is a level in from the line of the `function`, `then`, `else`,
`do`, `repeat` or bracket still open before it, or from its `if`,
`while` or `for`; a line that starts with what closes it lines up with
that line. What follows an open bracket on its line is what the rest
lines up with, and a function straight after `(` indents from its
keyword, both as lua-ts-mode has them once the code is whole. Where the
parser closes the block itself, with an `end` the text doesn't have, the
line after is in the block all the same.

Where the Emacs mode's indentation signals an error, the line is left as
it is and the error is noel's too: the command ends there, `C-M-\`
with the lines before it indented and the mark still active, and `RET`
with its new line at column 0.

Correctness is measured against the author's formatters (§24.6): for
formatter-clean code, reindenting every line must change nothing.

### 15.6 Structure-aware commands

- **Words and symbols**: word characters are letters, digits, and the
  punctuation the Emacs mode's syntax table makes word constituents: `$`
  in Go, Rust, JSON, C, C++, Java, Lua, C# and Protobuf; `$` and `%` in YAML, TOML, HCL,
  Starlark, Diff, go.mod, Dockerfile, justfile and Protobuf's text
  format; `%` in Makefiles and CMake; `$`,
  `%` and `'` in text; none in JavaScript/TypeScript, Python, shell,
  SQL, tree-sitter's queries, Zig and Kotlin. `M-f`/`M-b`/`M-d` move by words, so `M-f` stops inside `foo_bar`.
  Symbol characters are the word characters plus the symbol constituents
  of the mode's syntax table: `_` everywhere, `$` in JS/TS, and more in
  YAML, shell, SQL and Makefiles (the language table in `noel-syntax`
  lists them).
- **Sexps** (`C-M-f`, `C-M-b`, `C-M-k`, `C-M-SPC`, `C-M-t`, `C-M-u`, `C-M-d`):
  brackets and strings come from the syntax tree, which knows which
  brackets are code and which are in strings or comments. Everything else
  is a symbol. Without a tree, fall back to scanning characters. This is
  how the syntax-table modes move, and the step the tree-sitter modes'
  motion starts from (below). One thing the scan takes from Emacs's,
  which doesn't know where it starts: from a string's end, the closing
  quote opens a string that ends at the next such quote in the buffer,
  and going back from a string's start likewise. Another: a scan that
  starts in a comment moves over the brackets there as over code's,
  goes on in the code where the comment ends, and stops at a bracket
  in the comment that nothing there matches. In go.work and Protobuf
  the syntax table treats the slashes of `//` as symbol characters.
  Quoted text after the slashes can still contain literal brackets.
  In Protobuf the scan recognizes double quotes, even when a damaged
  declaration splits the string into several tokens. Single quotes
  do not hide brackets from the scan. Declaration motion still uses
  the syntax tree. In JavaScript a backward scan arriving from the
  next line skips a whole line comment, even with an unmatched quote.
  In TypeScript, the scan can still recognize a line or block
  comment whose opener the parser split into separate operators.
  Backquotes can pair across substitutions and line breaks.
  In TOML only arrays and inline tables count as lists. Between
  lists, scanning follows character syntax, including inside comments.
  An unmatched quote can stop a scan even while the parse is incomplete.
  In YAML, the character scan treats parentheses as punctuation,
  pairs single and double quotes and scans through comment text.
  In Dockerfiles and `go.mod`, the scan skips line comments beginning
  with `#` and `//` respectively and recognizes double quotes, including
  in text the grammar leaves opaque.
  In Makefiles, a hash inside a symbol stays part of that symbol.
  Escaped newlines continue comments, and the scan pairs single
  quotes, double quotes and backticks. In Elixir, `C-M-u` leaves a
  comment to find its enclosing block. Within the comment, `C-M-f`
  and `C-M-b` recognize quoted expressions. A standalone closing token
  can be its own expression during delimiter matching.
  In JSON the tree can skip balanced subtrees in complete code. In a
  literal or after an incomplete edit, motion can pair quotes across
  token boundaries. An apparent `//` inside a broken string need not
  start a comment.
  In TSX each tag's angle brackets pair for the character scan.
  The whole JSX element is a list, so `C-M-p` from inside a closing
  tag can reach the previous braced expression. In PHP short arrays
  use the character scan. Sentence motion can stop at a boundary
  between PHP and HTML. `M-=` uses the embedded trees too. Ruby list
  motion includes blocks, method parameters and interpolations.
  Empty lines and form feeds at the beginning of a line separate
  Ruby paragraphs. A line of spaces stays inside the paragraph.
- **Defuns** (`C-M-a`, `C-M-e`, `C-M-h`): per-language node types (Go
  `function_declaration` and `method_declaration`, Rust `function_item` and
  `impl_item`, and so on). In HCL and Terraform these commands navigate
  and mark blocks by their headers. The opening brace determines
  when point has entered a block. `M-q` uses the same headers to
  choose the block to reindent. The direct movement commands
  leave the mark alone. An unfinished block ends at the accessible
  buffer limit. The Emacs HCL package can loop there waiting for
  the nesting depth to fall. Both modes in noel stop at that limit
  even when the brace chosen by the scan lies in a string or comment.
  YAML uses block mapping pairs with no enclosing pair,
  including those inside a top-level sequence. In Diff mode a defun is
  a file's patch.
  Markdown uses the default defun scan for an opening delimiter at
  column zero. Its outline keys still navigate headings. In SQL,
  `C-M-a` and `C-M-e` move by statement. The default ANSI dialect
  recognizes statement keywords at the start of a line and ignores
  semicolons inside single-quoted strings and line comments. A per-buffer
  index tracks boundaries in the accessible portion of the file.
  If a statement search fails, it can reuse an earlier search's
  character offsets, including after edits. Noel remembers SQL
  searches and the relevant searches made by common editing commands
  in that buffer. Paragraph filling uses the ordinary text rules,
  including inside quoted values.
- **In tree-sitter modes** (JSON, Rust, Go, TypeScript, TSX, JavaScript,
  YAML, whose `C-M-f` alone still scans characters, TOML, shell, C, C++,
  Java, Lua, C# and Python, CMake and Protobuf, whose defuns alone are
  treesit's, and Zig, Kotlin and Swift, noel's own), sexps and defuns move as
  treesit's commands do (`crates/noel-syntax/src/structure/treesit.rs`):
  - Each language names the node kinds that are its lists and defuns,
    noel's own kinds, checked against the oracle's recordings.
  - `C-M-f`, `C-M-n`, `C-M-u` and `C-M-d` take the step the character scan
    above takes, if it stays inside the list around point and doesn't pass
    the next list. Otherwise they go past the next list, or fail with "No
    more list to move across", naming the list's last (or first) token.
    A count is taken a step at a time, as treesit takes it: `C-M-f`,
    `C-M-k` and `C-M-d` that can't go as far as asked leave point where
    they got to, and `C-M-k` kills nothing. The character scan of the
    other modes moves all the way or not at all.
  - `C-M-d` looks for the list to go into as treesit's own search
    does, which from inside a list's keyword, Lua's `while` or `end`,
    finds one outside that list.
  - `show-paren-mode` matches the first and last tokens of a list,
    Lua's `function` and `end`, and `repeat` with the condition after
    its `until`, and falls back to the character scan elsewhere.
  - `C-M-a` and `C-M-e` move between definitions. They go to the start
    of the line if only blanks precede the destination, or to the next
    line if only blanks follow it. C and YAML navigate top-level
    definitions. In C this includes typedefs and macro definitions.
    Inside a nested C function, `C-c C-q` reindents the outer function
    and `M-q` the inner one. In both C and C++, a preprocessor
    conditional from its opening directive through `#endif` is a list.
  - `C-M-h` is lisp.el's `mark-defun` over those motions: with a
    region it takes in the next defun, by lisp's `end-of-defun`, which
    a mode's own `C-M-e` isn't, and with no next one moves the mark
    past the blanks after it; a negative argument marks backward, and
    so does each `C-M-h` after it.
  - `blink-matching-paren` searches the 102,400 characters before
    point (`blink-matching-paren-distance`) alone, parsed on their own,
    as Emacs does when it narrows the buffer to them. A tree-sitter
    included range keeps the original buffer offsets. The parser reads
    rope chunks and reuses subtrees of the current tree. At the end of
    the range the backward scan can follow the tree's right edge.
    Optional feedback has a 2 ms parse budget. On Linux and macOS a
    prefix of at most 4 KiB uses the thread's CPU time so a scheduling
    pause cannot suppress the warning. Other searches use elapsed
    time and can retry from the enclosing declaration after 1 ms.
    A quit request cancels either search.
  - In Python, as python-ts-mode has it, `C-M-f` moves over sexp nodes,
    nearly every node, keywords and operators too, but scans characters
    in strings and comments; `C-M-n` goes by those sexps, by the tree
    alone, and `C-M-d` into lists. `C-M-u` is python-mode's own
    (`python-nav-backward-up-list`): out of the brackets around point,
    or else to the first statement of the block point is in, and from
    there to the start of the block around it; with a negative
    argument, to the block's end. In a string or a comment, and at the
    top level, it stays where it is and says nothing. python-mode finds
    blocks by the keywords that start their lines and by indentation,
    with the offset it guesses from the buffer's first block, and so
    does noel (`structure/python.rs`). On a function or class header,
    `C-M-h` (`python-mark-defun`) starts marking at the end of the
    line. Inside a triple-quoted string the two innermost quotes
    pair as string fences. The remaining quotes keep their ordinary
    syntax for character motion and `C-M-k`.
  - `C-M-t` swaps the named nodes before and after point, which
    treesit's search finds from the node at point, in a name or a
    comment too, falling back to the character scan's sexps where
    there aren't any.
  - `M-q` outside comments and strings reindents the innermost defun
    around point, or says "No defun detected at point".
  - In Go the character scan gives backquotes punctuation syntax.
    Brackets and comment openers inside raw strings can affect motion.
    A forward scan from inside a line comment can pair a bracket with
    a closing bracket on a later line.
  - In other modes the tree can still determine string boundaries.
    rust-ts-mode starts a raw string at its quote, so `r` is a
    symbol of its own; noel moves over `r"..."` as one string.
    cmake-ts-mode's has no bracket arguments or bracket comments, so
    Emacs takes `[[a b]]` for two lists; noel takes it for one string.
    lua-ts-mode's has no long brackets either: a `[[ ]]` string is two
    lists to Emacs, and a `--[[ ]]` comment ends with its first line,
    its later lines code; noel moves over each as what it is. (At the
    end of such a comment on one line, the oracle Emacs's forward
    `up-list` never returns; noel's says "At top level".)
- **Sentences and paragraphs** (`M-a`, `M-e`, `M-{`, `M-}`, `M-h`) are
  the mode's:
  - Where the Emacs mode names sentences (JSON's and TOML's pairs,
    YAML's mapping pairs, Dockerfile instructions, statements and
    declarations in Go, C, C++, Java, JavaScript, TypeScript, Lua, C#,
    Kotlin and shell scripts), `M-e` and `M-a` are
    `treesit-forward-sentence`: to the end of the next such node, or
    the start of the one before, nested as defuns are, and to the
    buffer's end or start when there aren't as many as asked for.
    Where the leaf at point is text to the mode (a comment, a heredoc,
    a JavaScript string's text; Go names none), and in the modes
    without sentences, they go by prose sentences. In Lua a string's
    text is text, and a comment one sentence, whatever it says.
  - `M-=` counts sentences as `forward-sentence` moves in the region's
    text alone, so in those modes it counts the mode's, in the tree
    that text has by itself, and an empty region has none; prose
    sentences signal "End of buffer" there.
  - In Python they are python-mode's `python-nav-forward-block` and
    `python-nav-backward-block`: to the next or the previous line that
    starts with a block's keyword, at any depth, past those in strings
    and brackets.
  - Paragraphs are separated as the mode's `paragraph-separate` has
    it: by a line of only a comment marker, `//` or stars, in the
    modes that set their comments up with c-ts-common (C, C++, C#,
    Java, Kotlin, Rust, JavaScript, TypeScript, Go and `go.mod`), so a comment's paragraphs are
    apart as text's are; by a `#!/` line in shell scripts; by blank
    lines everywhere. Prose sentences end with their paragraph, and
    filling a region goes by the same paragraphs.
  - `C-M-u` with a count greater than the levels around point goes out
    of those there are and says "At top level" from there. On the
    line that ends a shell heredoc it goes out of the heredoc. Shell
    mode treats the newlines around the body and end marker as string
    delimiters. In an unfinished heredoc, backward motion can still
    reach the opening newline. A scan from before the opening newline
    cannot use a brace in the body to close an outer list. A shell
    command argument can contain an unmatched bracket even when
    tree-sitter reports no error.
    List motion enters double-quoted strings and skips
    single-quoted patterns. A shell `case` pattern can include adjacent
    quoted words and parameter expansions. Its final parenthesis
    needn't close a list. A hash attached to a word is part of that
    word, including after an escaped space. A scan starting inside a
    comment can match an opening bracket with one on the next line.
  - In CMake buffers, motion uses the major mode's hash comment and
    double quote syntax even within bracket arguments. A backslash
    can escape a hash. Standalone grammar queries keep the bracket
    arguments and comments as parsed.
  - In HCL and Terraform a character scan pairs quotes from point.
    When edits break the parse, a string can cross error nodes and
    contain what looks like a line comment. Block motion and `C-M-u`
    use the enclosing literal in that case.
  - These keys, typed from every position of the samples in
    `tests/positions`, leave point where the oracle Emacs's modes do
    (`just position-dumps` records it, 25 samples and 13 keys). The
    keys that fall back on the character scan aren't compared where
    the scan is blind, in the sample with Lua's long brackets.
- **Comments**:
  - `M-;` (`comment-dwim`) comments or uncomments an active region;
    otherwise it jumps to the line's comment, or inserts one at
    `comment-column` (32), or at the code's indentation on a blank line.
    After code that reaches `comment-column` the new comment has one
    space before it, which is a space where tabs indent too. In the
    line's comment point goes after its starter and the blanks that
    follow, and a starter's last character may repeat
    (`comment-start-skip`): after both stars of `/** doc */`, and
    before the slash of `/**/`. In a comment with nothing but blanks
    in it, half of them, rounded down, stay before point.
  - A region that starts or ends inside a line is commented as
    `comment-region` has it, narrowed to the region: the first line
    from where the region starts and the last up to where it ends,
    with the starters of the lines between at the least indentation
    among them, the first line's counted from the region's start. In
    a language whose comments end with the line, what follows the
    region on its last line goes to a line of its own, indented as
    the mode has it. A tab that spans the starters' column becomes
    spaces up to the column, and what is left of it after the starter
    is a tab again where tabs indent (`move-to-column`).
  - `C-x C-;` comments the current line.
  - `M-j` continues a comment on a new line. In C, C++, C#, Java and Kotlin it goes by
    the line's text, as c-ts-common's does: a line with `//` continues
    with `//` in its column, one with `/*` with ` * ` under its star,
    and any other with its leading spaces. Elsewhere the new line
    starts with the comment's starter as Emacs reads it once the
    blanks before the break are gone: with the blanks that followed
    it, or bare when the break came straight after it (`# |text`
    leaves `#` and continues `#text`).
  - `C-x C-;` moves to the next line's indentation, and on the
    buffer's last line, which has none after it, to its own.
  - In a mode without comment syntax, including `diff-mode`, the
    command reads a starter in the minibuffer. It uses the answer as
    the literal text to insert and as a regexp when finding comments
    in that buffer. A zero-width match cannot start a comment.
- **Paren matching** (`show-paren-mode`): when point is just before an
  opening bracket or just after a closing one, highlight both brackets after
  `show-paren-delay` (0.125 s), using `show-paren-match`, or both in
  `show-paren-mismatch` if they don't match. Typing a closing bracket whose
  partner is off-screen shows "Matches `<line text>`" in the echo area
  until the next key (`blink-matching-paren`); a mismatch says "Mismatched parentheses", and
  a closer with no opener "No matching parenthesis found". With a
  zero repeat count, typing a closer still checks the character
  before point if it is that same closer. The search
  goes back 102,400 characters (`blink-matching-paren-distance`), and
  an opener further back than that is none; `show-paren-mode` looks as
  far as the text goes.
- **Filling**: `M-q` is `fill-paragraph` in text, YAML, TOML, Make and Diff,
  which fills the paragraph at or after point to `fill-column`. Paragraphs
  are separated by blank lines; lines after the first take the second
  line's prefix (blanks and list or quotation marks, as adaptive fill
  finds them), and sentences that ended with two spaces or a line keep two
  spaces. No line ends after a period that one space follows, which
  would look like a sentence's end: the word with the period goes to the
  next line too (`fill-nobreak-p`). A prefix argument justifies all
  but the last line by spreading extra spaces over the gaps between
  words. In text and ordinary JSON paragraphs the editor removes
  continuation indentation before joining lines. Undo in a region
  can therefore select a join without selecting the indentation.
  Markdown's filling is its own (below).
  In programming modes `M-q` is `prog-fill-reindent-defun`: in a
  comment or string, or on a line whose first comment starter is in one
  (a comment after code, or a starter that a string holds), it fills;
  elsewhere it reindents the defun around or before point. A region
  changes this only where point or the region's other end is in such
  text: then the region is filled, each of its paragraphs by itself.
  What filling does is the mode's: the modes that fill as C does (C,
  C++, C#, Java, Kotlin, Rust, JavaScript, TypeScript, Go) fill the
  comment at point and leave code and strings alone. When filling
  a region in Java, TypeScript or JavaScript, Noel removes repeated
  `//` leaders when joining lines and uses the second line's prefix
  when wrapping. Redo returns point to the last new line break.
  In JavaScript each JSDoc tag starts a new paragraph. Filling a
  description leaves its tag, parameter name and type annotation in
  place. YAML and `go.mod` fill a comment on point's line when the
  tree-sitter cursor is in it.
  In a YAML block scalar, filling covers all the paragraphs of the body
  and preserves the line with the `|` or `>` indicator. Python fills
  a comment or a string in triple quotes with point in it. A mode with
  no filling of its own (sh, CMake, TOML, Dockerfile, `go.work`, JSON, Lua, Bazel,
  Protobuf) fills the comment on point's line, and otherwise the
  paragraph as text, code and all, apart from the lines that start
  with comments. A line that starts with a comment starts a paragraph
  to `fill-paragraph`, which adds `comment-start-skip` to
  `paragraph-start`, in HTML too. So from a blank line before comment
  lines the paragraph is the first of them, with the code after it if
  code follows, and it is filled as text: its starter is a word like
  the others and no fill prefix, since `fill-context-prefix` takes no
  prefix that would start a paragraph. In Protobuf the syntax table
  treats `//` as symbol characters, so `M-q` in a line comment still
  looks for the surrounding definition.
  - In a JavaScript region a block comment opener on the second
    line stays in the text. The continuation lines get spaces up
    to the start of that comment's body.
  - Ruby counts interpolations as part of the surrounding string.
    Even with point on the code before a string, `#{` on that line
    can select paragraph filling. Explicit `M-q` can then join several
    statements onto one line and change how the program parses. Undo
    restores the original line breaks. This behavior is confined to
    filling. Ordinary code still takes the reindentation path.
    A heredoc includes its terminator through the following newline.
    A trailing comment on the opening line can extend into the first
    line of the body. Noel ends that special handling at the terminator.
  - In Makefiles `M-q` fills comments, variable assignments and groups
    of continued lines, including prerequisites. It removes continuation
    padding before wrapping, reserves a column for the backslash and
    aligns the backslashes at column 48 or a later tab stop. A rule or
    recipe on a single line stays unchanged.
  - In Markdown `M-q` fills as markdown-ts-mode does
    (`markdown-ts--fill-paragraph`), what point is in by itself:
    - In a list item, the item's own first paragraph, its lines after
      the first behind blanks to the column of the item's text (after a
      task's box). The marker is the paragraph's first word, so one
      blank is left after it.
    - In a block quote, the paragraph of point's line, behind that
      line's `>`s and the blanks after them, and in a list item there,
      blanks to its text too.
    - In an HTML comment, its paragraph behind blanks to the text after
      `<!-- `.
    - On a blank line before a list, the list's first item.
    - In a fenced or indented code block, or a table, nothing.

    The item, the quote's paragraph or the comment is all that such a
    fill sees of the buffer, as markdown-ts-mode narrows to it. Point
    moves into it first: from an item's second paragraph to the end of
    its first, where nothing is filled. Columns on its first line count
    from its start, so a nested item's first line may pass `fill-column`
    by its indentation. And its paragraphs are the lines that start with
    the prefix and the line before them, so a line that continues an
    item or a quote without its indentation or `>` is a paragraph of
    its own.

    Elsewhere `M-q` fills as text does, between paragraphs' ends as
    markdown-ts-mode moves over them (`markdown-ts--fill-forward-paragraph`):
    a list item is a paragraph, and so is a code block or table, which
    has no text to fill. So a paragraph that a list follows without a
    blank line isn't filled, and the list's last item is; and one that
    a fenced code block follows so isn't either. A comment line right
    above point's line that starts the paragraph is left out. On the
    blank lines after the buffer's last paragraph `M-q` fills that
    paragraph and deletes them. With a region, each paragraph in it is
    filled this way, wherever point is: a list item behind blanks to
    its text, but a block quote without its `>`s and a comment without
    its blanks, as text.

    Ordinary paragraphs use text mode's adaptive fill. A leading
    `*` can supply the prefix even when it touches the first word.
    Filling can therefore change Markdown emphasis. If both lines
    start with `*emphasis*`, joining them can remove the second
    opening `*` and use it to start a wrapped line. Undo restores
    the original text.
  - A line comment's paragraph is the lines that hold only a comment
    with the same marker (`//`, `///`, `#`, `--`), in whatever column,
    up to a line with only the marker, and the line of code above
    them that such a comment ends; its text is refilled behind the
    marker. The marker is the
    starter's character as often as it is repeated, so `---@param`
    continues a paragraph of `---` lines, and `//!` one of `//`. In a
    region, a line's prefix is taken off however its blanks are
    written, a marker alone on its line too. A comment after code
    continues with the prefix of the line below it, or with none in
    its column. On a line with only the marker, the
    paragraph is the one after it, or with none after it the one
    before, which takes in the lines without text and so loses them;
    filling drops the blanks that end a paragraph, so `// ` alone
    becomes `//`.
  - A block comment keeps `/*`, its ` * ` lines and `*/`; a string keeps
    its quotes. A Python docstring's closing quotes go on a line of their
    own after a blank one (python-mode's `pep-257` style). When an
    unterminated string reaches a paragraph break, filling stops
    there. Emacs can also reindent unrelated statements below it,
    changing which block they belong to.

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
  buffer without one is parsed for the index. While waiting for a
  background parse, `C-g` cancels the lookup without caching a partial
  index. The index is kept, with markers for its positions, until
  `*Rescan*` or a revert.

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
  - `C-y` appends the current kill. `M-y` does the same unless it follows
    a yank, when it replaces that yank with the preceding kill.
    `C-u M-y` opens the kill ring in the minibuffer. Choosing an entry
    appends it without moving the yank pointer. A following `M-y`
    appends the current kill.
  - `M-e` edits the search string in the minibuffer.
  - `M-c` toggles case sensitivity, `M-r` toggles regexp search.
  - `M-%` and `C-M-%` switch to `query-replace` with the current string.
- `C-g` first removes the part of the string that fails to match. If the
  whole string matches, it cancels and returns to the starting point.
- `RET` exits at the match. Any other command key exits and then runs
  (§11.5).
- Exiting leaves the mark at the starting point ("Mark saved where search
  started"). Every window showing the searched buffer displays `Isearch`
  in its mode line and the current match in the `isearch` face. Other
  visible matches get `lazy-highlight` in the search window alone after
  a short idle delay (0.25 s).
- A failed search followed by `C-s` wraps around the buffer.

**query-replace** (`M-%`) and **query-replace-regexp** (`C-M-%`):

- Prompts `Query replace (default foo → bar): ` for the search string, then
  the replacement, both with history.
- Answers:
  - `SPC`/`y`: replace; `DEL`/`n`: skip;
  - `!`: replace the rest; `.`: replace this one and stop;
  - `,`: replace and stay; `^`: go back to the previous match;
  - `q`/`RET`: exit; `E`: edit the replacement; `u`/`U`: undo the last or
    all replacements; `?`: help.
- An unrecognized key ends the query and starts the next command.
  For a prefix such as `C-x`, keep the entire key sequence. Batch
  Emacs can consume the key after the prefix in queued input, turning
  `C-x f 4 0 RET` into `C-x 4 0` and an answer to a save prompt.
- Limited to the region when one is active. Case is preserved in
  replacements (§8.6).
- How undo groups replacements must match Emacs; check it with the oracle.
- Ends with `Replaced 3 occurrences`.

Also in the search set: `replace-string`, `replace-regexp`, `how-many`,
`flush-lines` and `keep-lines`.

### Search result buffers

- `M-s o` (`occur`) searches the accessible text or active region.
  Numeric arguments add context. A negative argument adds preceding
  context only. A plain `C-u` collects matches or replacements. Source
  markers follow edits. In `*Occur*`, `n` and `p` move between matches,
  `RET` visits one, and `g` reruns the search. A count for `first-error`
  counts individual matches even when several share one result line.
- `C-x p g` (`project-find-regexp`) searches UTF-8 files on disk under
  the project root and displays matching lines in `*xref*`. With a prefix
  it asks for a starting directory and filename patterns. The worker
  checks cancellation between files and matches. Both result buffers
  support `next-error`. In a project or Dired search, `n` and `p` can
  step between matches on the same line. `r` reuses the search regexp
  and requests a replacement for the remaining matches after point.
  It checks the match positions in each live buffer before editing it,
  including any narrowing, and stops if the positions have changed.
  This operation leaves a suspended `fileloop-continue` available.

## 17. Files

### 17.1 Opening

`C-x C-f`, `C-x 4 f` and `C-x C-v`, plus command-line arguments:
`noel [-nw] [-q|-Q] [+LINE[:COL]] FILE...`. `-nw` is accepted and ignored
so shell aliases keep working, and `-q`/`-Q` skip the user config.

- A missing file opens an empty buffer with the message `(New file)`.
  When the containing directory is missing, `M-x make-directory RET RET`
  creates it and its parents.
- `C-x C-r` and `C-x 4 r` open an existing file read-only, in the
  selected window or another one respectively. Opening and rereading
  perform file I/O and decoding on a worker. A quit abandons the result
  and stops the worker between reads.
- Visiting a directory opens it in Dired (§17.6).
- `M-x set-visited-file-name` preserves undo history and marks the buffer
  modified. Undoing an old edit cannot mark the new path as saved.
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

`C-x C-w` asks before overwriting an existing file. If another buffer
visits the destination, both `C-x C-w` and `set-visited-file-name` ask
separately before sharing that file. Declining leaves the names and
files untouched. Confirming keeps the buffers distinct, for example
`notes.txt` and `notes.txt<2>`, with independent recovery copies.

`M-x diff-buffer-with-file` runs `diff -u` on a buffer's file and a copy
of the buffer, showing the command, the diff and `Diff finished` in
`*Diff*`. A read-only diff takes diff-mode's keys there: `n` and `p`
between hunks, `N` and `P` or `}` and `{` between files, special-mode's
(`g` runs the diff again), and in any diff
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
2. Choosing an existing file name with `C-x C-w` or saving a buffer
   without a visited file asks before overwriting. For a visited file
   whose mtime or size changed, ask
   `x has changed since visited or saved.  Save anyway?`.
3. Run the formatter (§19) and any language server save hooks. Check
   again for outside changes made while waiting.
4. Write.
   - Existing files take a short-lived advisory inode lock covering the
     write, any rollback and recording the result. `C-g` can cancel a
     wait for another writer. The name and stamp are checked again
     before modifying the destination. Other programs can choose to
     ignore advisory locks.
   - By default, write in place, as Emacs does with
     `make-backup-files nil`. That keeps the inode, hard links, ownership
     and permissions, and follows symlinks. Keep a private temporary
     copy of the original until the write and `fsync` succeed. Restore
     the original in place on failure. If restoration also fails, retain
     the temporary copy and report its name. For a new file, publish
     the completed temporary file only if the name is still free.
   - `file-precious-flag` instead writes a temporary file in the same
     directory, copies the mode bits, and renames it over the original.
5. Update `saved_tick`, mtime and size, delete the auto-save file, and show
   `Wrote /path/to/file`.

When `require-final-newline` is enabled, the final newline is added
before formatting. Text and programming modes use
`mode-require-final-newline` to choose their default.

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
possible. A missing file leaves the buffer and its recovery copy intact.
Invalid UTF-8 makes the buffer read-only on manual and automatic reloads.
Undoing the reread brings back the text before it, modified, as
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
`$XDG_STATE_HOME/noel/auto-save/session-ID/!path!to!file`, using a private
directory per editor session and Emacs's `!`-mangling of the resolved
name. Metadata in the session's `info/` directory records the original
name, modification time and size, save time and session ID. A name over 255 bytes, an ambiguous run of
exclamation marks or a non-UTF-8 path uses `sha256-` and the hex digest of
the path's bytes. The project trust store uses the same naming rule.
Each auto-save replaces the previous copy by renaming a private temporary
file after the write succeeds.

When two buffers visit the same file, the editor uses another private
session directory for the second copy. Each buffer keeps its own path
through subsequent auto-saves. Renaming a file or a draft without a
file moves its recovery copy to the new name. A failed `write-file`
after changing the visited name also moves the recovery copy. The
editor writes the new copy before removing the old one.

Only the buffer's own copy is deleted on save, revert or killing it.
Opening and closing a file leaves other sessions' copies alone.
Opening a file with a newer auto-save, including a file never saved to
disk, shows `x has auto save data; consider M-x recover-this-file`.
That command also discovers older versions and the previous flat
layout. When several copies exist, choose by number, newest first. TAB
shows their sessions, sizes and ages. Recovering writes a private copy
for this editor before reclaiming the selected abandoned version. An
advisory lock on the private session directory protects a live editor's
copies even during explicit recovery.

A crash or fatal signal (§22) saves modified files regardless of
`auto-save-default`, plus `*scratch*` and user-created, non-special
text buffers without file names. Return to the same buffer name and
run `M-x recover-this-file` to read such a draft. Minibuffers, messages
and process output are excluded.

### 17.6 Dired

`noel .`, visiting a directory, and `C-x d` all open a local Dired buffer.
`C-x 4 d` opens one in another window. With a prefix, both Dired
commands ask for listing switches before the directory.
`C-x C-j` selects the current
file in its directory, or the directory in its parent from Dired.
`C-x p d` completes a project directory. `M-x project-dired` opens
the root. `C-x C-d` displays a brief listing in another window.

| Keys | Effect |
|---|---|
| `n`, `p`, arrows, `C-n`, `C-p`, `SPC` | Move to a file name. |
| `RET`, `f`, `e`, `o`, `C-o` | Visit, visit in another window, or preview without selecting. |
| `v`, `a`, `^`, `j`, `q` | View read-only, replace the listing buffer, go up, go to a name, quit. The disabled-command prompt applies to `a`. |
| `g`, `l`, `s`, `(` | Reread, redisplay, toggle date/name sorting, hide or show details. `C-u s` edits switches. Supported switches are `aAltrSh`. |
| `m`, `u`, `DEL`, `U`, `* ?`, `t` | Mark, unmark, unmark backwards, clear all, clear a specific mark, invert ordinary marks. |
| `* /`, `* @`, `* *`, `% m`, `* N`, `M-{`, `M-}` | Select directories, links, executables or names matching a regexp, count marks, or move between marks. |
| `w`, `k`, `+`, `C`, `R`, `M` | Copy names, omit lines until refresh, create a directory, copy, rename, change mode in octal. |
| `H`, `S`, `Y` | Create hard, absolute symbolic or relative symbolic links. |
| `d`, `% d`, `~`, `#`, `x`, `D` | Flag a file, matching names, backups or auto-saves. `x` deletes flagged entries. `D` deletes marked entries or the file at point. |
| `A`, `Q` | Search marked files and directories, or query replace across them using xref and the multi-file replacement loop. |

The Rust directory reader runs on a cancellable worker. Each row keeps
the original name and metadata. Display escapes nonprinting bytes.
Hiding columns leaves the text searchable. Refresh restores window
positions by name, including the previous buffers of each window.
Ordinary marks and deletion flags are independent. With no ordinary
marks, a file operation uses point. A numeric prefix selects consecutive
entries. A plain `C-u` or bare `M--` uses point even with marks.
For example, `M-- D` selects the current entry for deletion and
`M-- 1 D` selects the previous one.
`l` refreshes just the selected rows, preserving omissions. On the
directory header it rereads the listing. Declining an overwrite leaves
the destination intact and records the skipped operation in `*Dired log*`.

`Q` visits the files with matches before asking about the first
replacement. It starts each file at the first result with mark at the
last result, and keeps the Xref listing available in another window.
It checks the buffer and file again before moving to a queued result.

File operations check the source against the listing and recheck source
and destination after prompts. They exclude `.` and `..` from destructive
operations. Deletion asks for confirmation and a nonempty directory
requires separate consent. Copying stages a new file or tree in the
destination directory. Recursive copies preserve symbolic links. A
rename updates visited names, recovery copies and language-server
associations, preserving unsaved edits and undo. Completed operations
in a batch survive a later error. A quit can interrupt between files
and between one-megabyte chunks while copying a regular file.
These checks cannot prevent a concurrent external rewrite during a
filesystem call. Deletion is permanent.

Scope is local directories on Linux and macOS. The listing is read-only.
Writable Dired, inserted subdirectories, remote access, shell expansions,
cross-filesystem moves and arbitrary `ls` switches remain outside this
implementation. The View keymap covers reading, scrolling, searching,
returning to Dired and resuming editing. In View, digits and `-` supply
the count for `RET`, which scrolls by display rows. Zero means one row,
negative counts scroll back, and counts larger than the window height
scroll a page with context. At the end, View shows how to quit with `q`.

Search uses Noel's regexp
engine on UTF-8 files and skips common generated files when descending
into directories. Project directory completion uses the project's file
list, so empty directories can be visited through `C-x d`.

## 18. Processes

All subprocesses run through one `ProcessTable`:

- Spawned with `sh -c COMMAND` in the buffer's `default_directory`, with
  stdout and stderr merged and stdin either closed or fed from a string.
  Formatters run a program and its arguments with stderr kept apart.
- Asynchronous commands use a pseudo-terminal for output by default,
  so tools that line-buffer terminal output can show progress as they
  run. Its size is the frame size at launch, with output processing off
  to preserve newlines and carriage returns. Stdin stays closed. If a
  PTY is unavailable or `process-connection-type` is false, output goes
  through a pipe. Synchronous commands and language servers use pipes.
- Environment: `TERM=dumb` and `NOEL=1` are added.
- Asynchronous processes (`M-x compile`, `M-&`) have a reader thread,
  which sends what it reads, and a waiter thread, which sends the exit
  status, through the table's channel; each send wakes the event loop
  (`Event::Wake`). The main loop decodes UTF-8 (lossy for broken bytes,
  keeping a sequence a read cut in two), appends to the process's buffer,
  and runs the sentinel once the process has exited and its output has
  ended, or 200 ms after it exited if something it started holds the output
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
- `C-o` previews the error, updates the current locus and keeps the
  compilation window selected. `M-x first-error` resets navigation and
  counts from the start. Zero and negative counts report the corresponding
  navigation error. The next `M-g n` starts at the first message.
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
| Gradle Kotlin (`gradle-kotlin`, `gradle-kotlin-legacy`) | `e: file:///src/Main.kt:12:5 message` and `e: /src/Main.kt: (12, 5): message` (`e:` error, `w:` warning, `i:`/`v:` info); `kotlinc` CLI output matches `gnu` |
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
- **Keymaps**. `[keys.global]` and named maps such as
  `[keys.prog-mode-map]` change bindings in those maps. A language or
  mode table (`[keys.rust]` or `[keys.rust-ts-mode]`) adds sparse
  bindings between minor modes and that mode's built-in map. A value
  of `false` explicitly masks a key, including a printable character,
  prefix or inherited binding. Configuration checks reject unknown
  commands, ambiguous spellings of the same key and prefix conflicts.
  `C-h k` and `C-h c` identify custom bindings by table and file.
  `C-h b` and `C-h w` use the effective bindings of the current buffer.
- **Diagnostics**. `noel --health [FILE]` uses the normal file detection,
  project trust store and setting precedence without visiting the file,
  asking questions or starting programs. It reports grammar, query
  overrides, server alternatives and formatter paths. Without a file it
  checks every language in the current directory. `-Q` skips user
  settings and query overrides. Config and query problems cause failure.
  Unavailable optional programs appear in the report.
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
- **Workers** take snapshots of what they need (an O(1) rope clone)
  and report through channels. Formatters, file reads and directory
  walks use short-lived workers. Background parses use the shared
  pool (§15.3).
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
| Key press to flushed frame, 2 MB file with syntax | p99 < 8 ms |
| Key press to flushed frame, 10 MB file (no syntax) | p99 < 8 ms |
| Incremental reparse after typing | < 5 ms (measured ≈ 1 ms, 90 KB Rust file) |
| Highlighting a visible screen | < 1 ms |
| Open 10 MB file to first frame | < 300 ms |
| Startup to first frame (`noel file.rs`) | < 50 ms |
| Memory | < 3 × file size, plus a fixed overhead |

`just bench` replays recorded key sequences through the headless
editor and reports per-key latency. Separate runs time a closing `)`
through the flushed frame at 120 places in each of the Rust, Go and
TSX samples at both 100 KB and 2 MB. Each run checks that retyping the
parentheses preserves the text. The syntax benchmark uses the same
parse budgets as redisplay (§15.3). It reports foreground work per
edit, how often a tree was still pending and how long a pending tree
took to become current after a single edit or the last key of a burst.
The text benchmark includes forward and backward backreference searches
and the time to stop a search after `C-g`. Benchmarks run before and
after any change to the text, syntax or display code.

`cargo bench -p noel-tty --bench latency` times headless input through
rendering bytes in memory. Its startup number includes creation of a
headless editor and the first grid. It excludes process launch and
terminal flush. Additional workloads cover malformed Rust, 256 visited
files, asynchronous process output, a non-Git directory walk, a 1 MB save
including rollback preparation and sync, and quitting a read stalled for
50 ms by a FIFO. Set `TMPDIR` to measure real filesystem latency on a
particular volume. Use `NOEL_BENCH_WORKLOADS_ONLY=1` to run only these
additional workloads. Set `NOEL_BENCH_LSP=/path/to/clangd` to include
a live C server, with initialization in the open time and change
notifications sent while typing. The server is skipped by default.
The live C trace times both the first encoded frame and the complete
command through its last frame and change flush. Both keep the 2 ms
budget. A slow on-type formatting reply can separate them (§27.8).
The benchmark also prints how many syntax trees were still pending
after rendering and the latency until those trees became current.
`NOEL_BENCH_STRICT=1` gives a failing exit status for any reported
budget overrun. Use it on an otherwise idle benchmark host.

`just bench-compare REVISION RUNS` alternates two release builds of
the same keystroke benchmark. It checks median wall p99 against these
budgets and against the baseline revision. See
[Performance measurements](performance.md) for the thresholds,
diagnostic CPU clock and measured results.

`just bench-tty` starts a fresh release process for each file in a
local pseudo-terminal. It times launch through the first visible file
frame, then 200 individual insertions and deletions through the changed
cell and cursor reaching the terminal emulator. It reports p50 and p99
without adding a settling interval. On Linux it also samples resident
memory at the first frame and uses the 1 KB text session as the estimate
of fixed overhead. `NOEL_BENCH_STRICT=1` applies here too. These figures
include local PTY transport and terminal parsing. OS caches remain warm.
Network round trips and display hardware are outside the measurement.

`just bench-editors [RUNS]` drives the same terminal through fresh
sessions of noel, the pinned Emacs and Helix. It checks the saved bytes
after every session and reports per-editor medians, including Linux
peak resident memory through the last edit. See
[the comparison](performance.md#comparing-terminal-editors) for the
fixtures, defaults and interpretation.

## 24. Testing

### 24.1 Unit tests

Every crate has unit tests.

### 24.2 Property tests

With `proptest`:

- random edit sequences on `Text` must agree with a `String` model;
- markers stay ordered and in bounds;
- undoing everything restores the original text and the unmodified flag;
- undo then redo is a no-op;
- the Emacs regex translator agrees with an Emacs-generated corpus.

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
  ring and the last message. The hook sees point before the command
  loop moves it out of invisible text. Noel records that position too.
  The next key starts at the adjusted cursor in both editors.
- The results are committed as `*.expected.json`, so `cargo test` checks
  noel against them without needing Emacs installed.
- Both runners use a fixed directory basename in a private parent
  under `/tmp`. `M-/` can insert the name and subsequent commands can
  edit it. The Emacs harness clears regexp match data after parsing
  the input keys. When it reuses a worker it also clears the previous
  file's encoding scratch buffer before opening the next file.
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
- `just oracle-startup` runs the actual noel and oracle Emacs binaries
  with `-nw -Q` and no harness. It checks empty startup, mode selection by
  extension, bracketed paste, resize, suspend and resume under a shell
  and quitting with unsaved changes. Both xterm and Kitty keyboard input
  are tested. The comparison accounts for the menu row (§2) and checks
  the cursor, buffer text, save question and saved file.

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

Random input never panics noel, hangs it or overflows its stack.
`crates/noel-core/tests/random_keys.rs` runs sessions of random steps in
the headless editor, each visiting a small file in one of the languages:
key sequences bound in any keymap, characters (some wider than a byte or
narrower than a column), commands by name through `M-x`, prefix arguments,
answers to questions, pastes, and resizes down to a frame of one cell. A
session stops at the first panic, wherever it was caught (§22), and the
test then shortens it a step at a time and fails with the keys to type.
A session that runs on has `C-g` typed at it, as random keys can define a
macro that never ends, in Emacs too; it fails only if that doesn't end
it. The sessions run with a `PATH` that holds only a `sh` that does
nothing, so no command line made of random keys runs. Each session
confines Dired navigation and operation destinations to its fixture.

`cargo test` runs the same 64 sessions each time. `just fuzz` runs more,
from a new seed it prints, or from the one given (`just fuzz 1 SEED`
repeats one session). A failure is fixed with an oracle case, where an
oracle can see it, or a headless test.

`NOEL_FUZZ_NARROW=1 just fuzz` starts each session with a random buffer
restriction. After each edit, navigation command, paste or resize, it
checks the hidden text byte for byte and checks point, window starts
and screen rows against the accessible range.

Random keys also find where noel differs from Emacs, which the
hand-written oracle cases find only where someone thought to look.
`just oracle-fuzz` makes batch oracle cases (§24.4) at random across
selectable profiles (`NOEL_FUZZ_PROFILE=text|modes|minibuffer|windows|all|expanded|languages|config|varied|workflows|sessions`):
a short buffer (in text mode or one of the tree-sitter language modes,
or in the one mode `NOEL_FUZZ_MODE` names, `lua-ts-mode`),
point somewhere in it, and a random sequence of editing, motion,
minibuffer, or window keys. A persistent oracle Emacs worker (`--serve` in
`tests/oracle/harness.el`) records each case and noel runs it. A case they
differ on is shortened a key at a time, recorded again each time, until
every key left is needed; cases that shorten to the same keys are one
finding. The findings are written to `target/oracle-fuzz` as cases with
their recordings, to move into `tests/oracle/cases` with the fix, or into
`known-divergences.txt` and its exact JSON ledger. Both the original
and the reduction are verified with a fresh Emacs on a discrepancy.
A TSV under `target/oracle-fuzz` records every seed, its mode and whether
it matched, reproduced an exact reviewed difference, differed unexpectedly,
or had no recording. The expanded profile adds multi-buffer workflows
and covers the modes available in the oracle. The `sessions` profile
transfers a task into a handoff, revisits edits in both files after
undo and prompt cancellation, writes a third file and returns to an
earlier buffer. These cases also exercise saved window configurations
and position registers. The separate `config`
profile varies the starting documents for `go.mod`, YAML and Dockerfile.
The `varied` profile adds Makefiles, Elixir and `go.work` to those
documents. For the [supported language filters](../tests/oracle/README.md),
including Java, TypeScript, Ruby and JSON, `NOEL_FUZZ_MODE` adds three
starting documents for the selected mode. Unfiltered seed streams stay
unchanged. A JSON Lines archive keeps each input and both outcomes
for offline replay. The [campaign
report](../tests/oracle/campaign.md) distinguishes disagreements from
timeouts.
The comparison needs the oracle Emacs, so `cargo test`
doesn't run it. For these cases and the batch recordings, line motion
uses the display layout without wrapping, as batch Emacs has no screen
edge. Tabs, wide characters and outline folds still affect motion.
The batch harness disables visual line movement. Across folds the
goal is a physical column and the motion skips the hidden lines.

The Emacs regex translator is also fuzzed (`crates/noel-text/tests/regex_corpus.rs`):
`cargo test` runs a panic fuzzer over random patterns, and `just regex-fuzz`
differentially checks random Emacs patterns and texts against `/opt/bin/emacs`.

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
  - `third_party/emacs/` is read-only and its `CLAUDE.md`/`AGENTS.md` don't apply;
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
  | `just bench-compare [REVISION] [RUNS]` | Check keystroke budgets and regressions (§23) | phase 1 |
  | `just bench-tty`, `just bench-editors [RUNS]` | Measure real terminal sessions (§23) | phase 1 |
  | `just bench-trees` | Measure editing and scrolling in mixed-language buffers | phase 5 |
  | `just dist` | Build a stripped release binary and its debug info into `target/dist` | now |
  | `just deb [REVISION]`, `just rpm [RELEASE]` | Package the `just dist` binary for Debian or as an RPM into `target/dist`, with pinned cargo-deb and cargo-generate-rpm | now |
  | `just fuzz [SESSIONS] [SEED]` | Type random keys at the headless editor, from a new seed or the one given (§24.9) | phase 7 |
  | `just fetch-emacs` | Download the Emacs snapshot pinned in `third_party/emacs-version.txt` | now |
  | `just install-emacs` | Build the pinned Emacs commit with noel's tree-sitter library into `/opt/emacs-REV-tsVERSION` and link `/opt/bin/emacs`, the oracle Emacs (§4) | now |
  | `just oracle` | Regenerate batch oracle expectations with the oracle Emacs (§24.4) | phase 0 |
  | `just oracle-tty` | Record terminal oracle screens with the oracle Emacs (§24.5) | phase 3 |
  | `just release-pty` | Compare the release binary with portable terminal recordings | now |
  | `just release-pty-live` | Run the release checks and live comparisons with the pinned Emacs | now |
  | `just command-coverage` | Regenerate the [command coverage report](command-coverage.md) and verify the behavior checklist | now |
  | `just oracle-fuzz [CASES] [SEED]` | Type random keys at noel and at the oracle Emacs, and report where they differ (see §24.9 for `NOEL_FUZZ_PROFILE`) | phase 7 |
  | `just regex-oracle` | Record the oracle Emacs's regexp matches for the search corpus (§8.6) | phase 4 |
  | `just regex-fuzz [CASES] [SEED]` | Differentially fuzz the Emacs regex translator against the oracle Emacs (§24.9) | phase 7 |
  | `just sync-queries` | Copy highlight queries from the grammar crates at their pinned versions (§15.2) | phase 5 |
  | `just grammars` | Regenerate the vendored grammars' parsers with the pinned tree-sitter CLI and run their tests; `just grammars check` fails if one is out of date (§15.1) | phase 6 |
  | `just sql-referee [FILES]` | Check SQL with Postgres's parser (`pglast`, through `uv`) and SQLite's, beside the vendored SQL grammar: with no files, each example of noel's grammar changes; with files, how each fares (§15.1) | phase 6 |
  | `just highlight-dumps` | Record the author's Emacs's faces for the highlight samples (§15.4) | phase 5 |
  | `just imenu-dumps` | Record the imenu index the author's Emacs modes, or Emacs's tree-sitter modes, build for the samples in `tests/imenu` (§15.6) | phase 6 |
  | `just position-dumps` | Record where the oracle Emacs's modes leave point for sentence, paragraph and up-list keys typed from every position of the samples in `tests/positions` (§15.6) | phase 7 |
  | `just compile-oracle` | Record the oracle Emacs's messages, faces and SGR handling for the error-pattern fixtures (§24.7) | phase 6 |
  | `just lsp-smoke` | Check the LSP client against the real servers installed (§27.12) | phase 7 |

## 26. Open questions

None at the moment.

Resolved on 2026-11-09, with the language server client (§27):

- **Watched files** use inotify on Linux and FSEvents on macOS (§27.11).
- **Semantic tokens and inlay hints**: on by default wherever the server
  provides them, as in `emacs -Q` with Emacs 32's eglot (§27.9); a
  config turns them off with `eglot-ignored-server-capabilities`.
- **eglot in batch Emacs**: the harness runs eglot with the fake server
  (§27.12), and the `lsp-*` cases are recorded with the oracle Emacs.
  Its `<wait>` also lets the answers jsonrpc holds during a wait run,
  as an idle Emacs would, and it clears the echo area before eldoc's
  buffer-local `pre-command-hook` reprints its message, as reading the
  key does. `<wait>` is a key bound to a command, in the harness and in
  noel's runner, so a question a server's request asks while it waits
  reads the keys after it.

Resolved on 2026-10-25:

- **License**: MIT, chosen on 2026-10-27; no Emacs code is copied or translated (§4, D12).
- **Mojo**: out of scope.
- **Toolchain**: clang 21 from `/opt/llvm-21` (§25).
- **Development commands**: a top-level `justfile` (§25).
- **Clipboard reading**: `C-y` never reads the system clipboard, as in
  Emacs. The terminal's paste covers it (§9.4).
- **Auto-save location**: a separate state directory (§17.5).
- **Scope.** `M-x shell`, VC, `M-x man` and `M-x grep` remain outside the supported command set (§2.2).
- **Terminal sizes**: standard sizes (§24.5).

## 27. Language servers

noel talks to language servers as eglot, Emacs's LSP client, does in the
oracle Emacs, and through the facilities eglot drives there: xref for
definitions and references, flymake for diagnostics, eldoc for
documentation in the echo area, `completion-at-point`, and refactor.el
(new in Emacs 32) for renaming and code actions. The behavior comes from
the snapshot's `lisp/progmodes/eglot.el`, `flymake.el`, `xref.el` and
`refactor.el`, `lisp/emacs-lisp/eldoc.el` and `lisp/jsonrpc.el`.
`emacs -Q` starts no server by itself, and the author's Emacs config has
no LSP setup, so this is beyond parity (roadmap Phase 7): the spec is
`emacs -Q` after `M-x eglot`, or with `eglot-ensure` in a mode hook. As
everywhere, noel uses the Emacs names: `eglot`, `eglot-ensure`,
`xref-find-definitions`, `flymake-goto-next-error`.

### 27.1 Servers and projects

**Programs.** Each language (§15.1) has the servers `eglot-server-programs`
lists for its Emacs mode. When there are several, the first one on `PATH`
runs (`eglot-alternatives`). `M-x eglot` instead asks
`[eglot] More than one server executable available: ` when more than one is
installed. With none installed, `eglot-ensure` warns with the error
(`None of 'clangd, ccls' are valid executables` for a row with
alternatives), and `M-x eglot` says it can't find the program and asks
for one.

| Language | Servers, in order |
|---|---|
| Go, Go module, Go workspace | `gopls` |
| Rust | `rust-analyzer` |
| TypeScript, TSX, JavaScript | `typescript-language-server --stdio`, one server for the three (eglot lists `rass ts` first, which is looked up as one program name and never found) |
| Python | `rass python`, `pylsp`, `pyls`, `basedpyright-langserver --stdio`, `pyright-langserver --stdio`, `pyrefly lsp`, `ty server`, `jedi-language-server`, `ruff server`, `ruff-lsp` |
| JSON | `vscode-json-language-server --stdio`, `vscode-json-languageserver --stdio`, `json-languageserver --stdio` |
| Shell | `bash-language-server start` |
| C, C++ | `clangd`, `ccls`, one server for the two; C++'s language id is `c++`, eglot having none for it but its mode's name |
| CMake | `neocmakelsp stdio`, `cmake-language-server` |
| Java | `jdtls`, `java-language-server` |
| Kotlin | `kotlin-language-server` |
| Dart | `dart language-server --client-id emacs.eglot-dart` |
| YAML | `yaml-language-server --stdio` |
| TOML | `tombi lsp` |
| Nix | `nil`, `rnix-lsp`, `nixd` |
| Markdown | `marksman server`, `vscode-markdown-language-server --stdio` (`markdown-ts-mode` counts as `markdown-mode`) |
| Lua | `lua-language-server`, `lua-lsp` |
| Ruby | `solargraph stdio`, `ruby-lsp` (noel uses Solargraph's stdio transport because its LSP client uses pipes) |
| ERB | `herb-language-server --stdio` |
| Vue | `vue-language-server --stdio` |
| Svelte | `svelteserver --stdio` |
| PHP | `phpactor language-server`, `php vendor/felixfbecker/language-server/bin/php-language-server.php` |
| Elixir, HEEx | `language_server.sh`, `start_lexical.sh`, one server for the two |
| Scala | `metals`, `metals-emacs` |
| C# | `omnisharp -lsp`, `OmniSharp -lsp`, `csharp-ls` |
| CSS, SCSS | `vscode-css-language-server --stdio`, `css-languageserver --stdio` |
| HTML, MHTML | `vscode-html-language-server --stdio`, `html-languageserver --stdio` (language id `html`) |
| XML | `lemminx` |
| GraphQL | `graphql-lsp server -m stream` |
| Astro | `astro-ls --stdio` |
| Prisma | `prisma-language-server --stdio` |
| LaTeX | `digestif`, `texlab` |
| Typst | `tinymist`, `typst-lsp` |
| Haskell | `haskell-language-server-wrapper --lsp`, `static-ls` |
| OCaml, OCaml interface | `ocamllsp`, one server for `.ml` (`ocaml`) and `.mli` (`ocaml.interface`) |
| Clojure | `clojure-lsp` |
| Erlang | `elp server`, `erlang_ls` |
| Gleam | `gleam lsp` |
| Fish | `fish-lsp start` |
| Nushell | `nu --lsp` |
| Odin | `ols` |
| GLSL | `glsl_analyzer` |
| WGSL | `wgsl-analyzer` |
| CUE | `cue lsp`, `cuelsp` |
| Rego | `regal language-server`, `regols` |
| Zig | `zls` |
| Swift | `sourcekit-lsp` |
| Dockerfile | `docker-langserver --stdio` |
| Terraform | `terraform-ls serve` |
| Protobuf, Bazel, Makefile, SQL, Diff, justfile, Text | none |

A buffer's language id is its Emacs mode's name without `-ts-mode` or
`-mode` (`go`, `go-mod`, `rust`), except where eglot's table gives one:
`typescript`, `typescriptreact`, `javascript`. The config can replace a
language's servers (§27.10).

**Projects.** A server belongs to a project: the Git repository around the
buffer's directory, found as `C-x p f` finds it (§17.1), or else the
buffer's directory alone (eglot's transient project). There is one server
per project and table row. It manages every buffer that visits a file
under the project root in one of the row's languages, including buffers
visited after it started, which it takes over as eglot's
`after-change-major-mode-hook` does. The project's nickname, the root
directory's last component, names the server in the mode line and
messages.

**Starting.**

- `M-x eglot` starts a server for the current buffer's language and
  project. If one is already running, it first asks
  `[eglot] Shut down current connection before attempting new one? (y or n)`.
  `C-u M-x eglot` asks `Enter program to execute (or <host>:<port>): `,
  with the guessed command already in the minibuffer. noel connects only
  to programs, so a `host:port` answer is an error.
- `eglot-ensure = true` in a language's config (§27.10) starts one after
  visiting a file, as `(add-hook 'go-ts-mode-hook #'eglot-ensure)` does:
  once the command that visited the file ends, and only if no server
  manages the buffer.
- The program runs directly, not through `sh -c`, in the project root.
  Its stdin, stdout and stderr are three pipes. Like other subprocesses it
  gets its own process group, `TERM=dumb` and `NOEL=1` (§18). eglot's
  processes are `:noquery`, so a running server doesn't make `C-x C-c`
  ask `Active processes exist`. Exiting noel kills them as it kills
  others.
- The `initialize` request sends the process id, the root as `rootUri`
  and as the one workspace folder, and `clientInfo` (`noel` and its
  version). It also sends the client capabilities: those of `emacs -Q`'s
  eglot, minus what noel doesn't do (§27.11), with UTF-8 positions first
  (below) and inlay hint refreshes (§27.9). `just lsp-oracle` records
  eglot's, and a test checks noel's against them, but for
  `tests/lsp/known-divergences.txt`. Its `initializationOptions` come
  from the config.
- The command waits up to `eglot-sync-connect` (3 s) for the answer, and
  `C-g` stops the wait. After that the connection finishes in the
  background: `[eglot] Waiting in background for server ‘EGLOT
  (noel/(go-mode ...))’`, naming the connection. If `initialize` hasn't
  been answered after `eglot-connect-timeout` (30 s), the server is shut
  down: `[eglot] Timed out after 30 seconds`. On success, `[eglot]
  Connected! Server ‘gopls’ now managing ‘(go-mode ... go-work-ts-mode)’
  buffers in project ‘noel’.`, the list being the Emacs modes of the
  row. eglot's own messages, warnings and errors curve their quotes, as
  `substitute-quotes` does, so noel's do too; text in them that came
  from elsewhere (a buffer name, a server's message) keeps its own.

**Stopping.**

- `M-x eglot-shutdown` sends `shutdown` and then `exit` (``[eglot] Asking
  EGLOT (noel/(go-mode ...)) politely to terminate``, naming the
  connection as eglot names it for jsonrpc) and kills the server if it
  hasn't exited after a short wait. Its buffers stop being managed, and
  its events and stderr buffers are killed, unless `C-u`. `M-x
  eglot-shutdown-all` does this for every server, and `M-x
  eglot-reconnect` restarts one, keeping its events buffer (`[eglot]
  Reconnected!`).
- Whenever a server exits, jsonrpc's sentinel adds a `bye` line to the
  events buffer and says `[jsonrpc] Server exited with status N`.
- With `eglot-autoshutdown` (off by default), killing the last buffer a
  server manages shuts it down.
- When a server exits unexpectedly, noel reconnects if it had answered
  `initialize` more than `eglot-autoreconnect` (3) seconds before:
  `[eglot] (warning) Reconnecting after unexpected server exit.` Sooner,
  it says `[eglot] (warning) Not auto-reconnecting, last one didn’t last
  long.` A server that never answered `initialize`, or any server with
  `eglot-autoreconnect` nil, isn't reconnected, and nothing is said, as
  eglot arms reconnection only once it connects. eglot's warnings say
  `(warning)` and are logged in `*Warnings*` too.

**Logs.** Each server has an events buffer, with every message in and out
as eglot logs it (trimmed to `eglot-events-buffer-config`'s 2 000 000
characters), and a stderr buffer. `M-x eglot-events-buffer` and `M-x
eglot-stderr-buffer` show them, under eglot's names. They are the first
place to look when a server misbehaves.

### 27.2 Protocol and threads

The `noel-lsp` crate holds the protocol: `Content-Length` framing,
JSON-RPC 2.0 messages through `serde_json`, and the LSP types noel uses,
written as serde structs that ignore unknown fields. Values noel passes
through without reading stay `serde_json::Value`: initialization options,
workspace configuration, command arguments, and the `data` of code actions
and completion items. The crate knows nothing of buffers or the editor,
so it is tested on its own.

Threads follow D7 and §21. Each server has four:

- a **writer** that owns the server's stdin and writes what the main
  thread sends it over a channel, so a server that stops reading never
  blocks the editor;
- a **reader** that parses frames and JSON from stdout, then puts the
  decoded messages in the server table's channel and sends `Wake`;
- a **stderr reader** for the stderr buffer;
- a **waiter** for the exit status.

The main thread drains the channel as it drains the process table's
(`poll_processes`, §18).

**Requests** carry ids. A table of pending requests says what to do with
each answer, for example "show hover text in buffer B if it is still at
version 12 with point at 4031". Most requests don't block anything: eldoc,
diagnostics, semantic tokens and inlay hints apply their answers when they
arrive, and drop answers that are out of date. Commands that need an
answer before they can go on (`M-.`, renaming, code actions, formatting,
completion) wait for it as a formatter's caller does (§19), in a loop that
keeps handling events. `C-g` stops the wait, forgets the request and sends
`$/cancelRequest` (`eglot-advertise-cancellation`). A request also fails
after `jsonrpc-default-request-timeout` (10 s). The mode line counts the
requests still unanswered.

**Server messages.**

- **Requests noel answers:**
  - `workspace/configuration`, from §27.10;
  - `workspace/applyEdit` (§27.8);
  - `window/showMessageRequest`, by asking with completion as eglot does;
  - `window/workDoneProgress/create`;
  - `workspace/workspaceFolders`;
  - the semantic token, inlay hint and diagnostic `refresh` requests;
  - `client/registerCapability` and `client/unregisterCapability`: watched
    files (below); any other capability is warned about, as eglot does
    (`Server tried to register unsupported capability ‘x’`).

  Any other request is answered with `null`, as eglot answers outside its
  strict mode.
- **Notifications:**
  - `textDocument/publishDiagnostics` (§27.5);
  - `window/showMessage`, shown in the echo area after `[eglot] `;
  - `window/logMessage`, logged to the events buffer;
  - `$/progress`, shown in the mode line (`eglot-report-progress`).

**Mode line.** A managed buffer's mode line shows eglot's ` [eglot:noel] `
where Emacs's `mode-line-misc-info` goes, before `display-time-mode`'s
clock. After `eglot:noel` it can add, separated by `/`: `error` (in
`compilation-mode-line-fail`) after an error from the server, which `M-x
eglot-clear-status` clears; the number of requests not yet answered (in
`warning`); and the average progress of the work the server reports, such
as `42%`. Flymake and ElDoc add their minor-mode lighters (§27.5,
§27.6). The terminal oracle records the order of the pieces.

### 27.3 Positions and text synchronization

**Position encodings.** LSP positions are a line and a column, and the
column's unit is negotiated in `general.positionEncodings`. eglot offers
`utf-32`, `utf-8` and `utf-16`, in that order. noel offers `utf-8` first,
then `utf-32` and `utf-16`: a UTF-8 position is a row and a byte column,
which is exactly the tree-sitter `Point` noel already has (§8.1), so it
needs no conversion. A server that names no encoding uses `utf-16`, the
protocol's default. Conversions live in `noel-text`
(`Text::lsp_position`, `Text::from_lsp_position`):

- With ropey's `metric_utf16` and `metric_chars`, a UTF-16 or character
  column takes O(log n).
- A column past the end of its line means the end of the line, and a
  line past the last means the end of the buffer, as eglot's
  `eglot-move-to-*-linepos` functions clamp them.
- A column inside a character, such as half of a surrogate pair, means
  that character's start.
- Lines end at LF, as noel counts them (§8.1). A DOS file's buffer holds
  LF only, and servers see that text, as with eglot. LSP also ends a
  line at a lone CR, which noel and Emacs don't, so positions after a
  lone CR on its line are off, as they are in eglot.

**Documents.**

- A managed buffer is a document with a version (eglot's `docver`): 0 on
  `didOpen`, then one more for each change.
- `textDocument/didOpen` is sent when a buffer becomes managed.
- `didClose` is sent when it stops being managed: its buffer is killed,
  or its server shuts down. `C-x C-w` to another file closes the
  document and opens the new one. A revert changes the text only where
  the file differs (§17.4), so the server is told of those edits, where
  eglot's revert hooks close and reopen the document.
- Saving sends `willSave` before writing and `didSave` after (with the
  text, as eglot sends it). With `willSaveWaitUntil`, noel applies the
  server's edits if they arrive within 0.5 s and ignores any error, as
  eglot does.

**Changes.** A managed buffer's text keeps the changes its server hasn't
been told of (`Text::track_lsp_changes`): `Text::replace` records each
edit's range as LSP positions in the server's unit, taken before the edit,
and the text it inserted. A batch can't be worked out from the change log
(§8.2) afterwards: by then a later edit may have changed what an earlier
one inserted, which is why eglot records changes in
`after-change-functions` too. Past 4096 changes or 4 MB inserted, and
after `Text::reset`, only the whole text will do.

- Changes are sent `eglot-send-changes-idle-time` (0.5 s) after the last
  one (a timer deadline, §21), and before any request, `willSave` or
  `didSave`, as eglot sends them. Changes made outside a command (a
  revert by `auto-revert-mode`, a server's own edit) are scheduled the
  same way.
- They are incremental unless the server's `textDocumentSync` asks for
  the whole text (kind 1); then each `didChange` carries it. So does one
  sent after the text kept too much, which eglot calls `:emacs-messup`.
  As eglot does, noel opens, changes and closes documents whatever
  `textDocumentSync` says.

Keeping a server's copy of the text identical to the buffer is the
client's central invariant, and §27.12 tests it directly.

### 27.4 Cross-references

**Keys**, global as `xref.el` binds them:

| Key | Command |
|---|---|
| `M-.` | `xref-find-definitions` |
| `M-,` | `xref-go-back` |
| `C-M-,` | `xref-go-forward` |
| `M-?` | `xref-find-references` |
| `C-M-.` | `xref-find-apropos` (`workspace/symbol`) |
| `C-x 4 .` | `xref-find-definitions-other-window` |
| `M-g .`, `M-g M-.` | `xref-find-by-kind`: declaration, implementation or type definition |

**Finding.**

- In a managed buffer, the identifier is the one at point, with no
  prompt (eglot turns `xref-prompt-for-identifier` off). With `C-u`,
  noel prompts for it, completing over the server's workspace symbols,
  as eglot's identifier table does.
- A single result jumps there and pushes the old position onto the xref
  history (`xref-history-storage` is `xref-global-history`). It then
  recenters and briefly highlights the line, as `next-error` does (§18).
- Several results go to `*xref*`, grouped under their file names,
  relative to the root of the `project-current` (a Git repository) if
  there is one, else absolute (`xref-file-name-display`); each line is a
  location's line number, a colon and the line's text. Point starts at
  the top. Its keys are xref's: `n`/`p`, `N`/`P` between files, `RET`,
  `TAB`, `C-o`, `.`/`,` and `M-,`. `*xref*` is a `next-error` source
  (§18): `M-g n` goes to the item after the one point is on there.
- A location in a file nobody visits is visited. A file outside the
  project isn't managed, as `eglot-extend-to-xref` is off.
- Only `file:` URIs are understood. The others some servers use for
  generated or library sources (`jdt:`, rust-analyzer's virtual files)
  are an error. noel spells a file's URI as eglot does, percent-encoding
  all but the unreserved characters, the sub-delimiters, `/` and `@`,
  and finds the buffer for a server's URI by its file, as servers spell
  URIs their own way.
- Going back to a place in a buffer since killed fails with `The marked
  buffer has been deleted`, as xref's dead markers do.
- Messages are xref's: `No definitions found for: foo`, `No references
  found for: foo`, `At start of xref history`, `At end of xref history`.

**Without a server**, `emacs -Q`'s xref falls back to tags tables and asks
`Visit tags table (default TAGS): `. noel has no tags tables, so in a
buffer no server manages, the xref keys fail with
`No xref backend here (start one with M-x eglot)`: noel's own message,
and a deliberate divergence.

### 27.5 Diagnostics

A managed buffer has flymake on, with eglot's backend.

**Reports.**

- A `publishDiagnostics` for the buffer's current version replaces the
  previous push report. One for another version is dropped, and one with no
  version counts as current, as in `eglot--flymake-handle-push`.
- When a server advertises `diagnosticProvider`, noel also issues pull
  diagnostics (`textDocument/diagnostic`) on open and after edits,
  caching `resultId` so `unchanged` reports avoid redundant work. Push
  and pull reports have separate lifetimes. Identical diagnostics appear
  once and remain until both sources clear them.
- Diagnostics for files nobody visits are kept for the project listing.
- A diagnostic whose range is empty covers the symbol at its start, or
  else its whole line, as `flymake-diag-region` widens it.
- Each buffer keeps its diagnostics in a vector sorted by position. The
  same change-log pass that serves the syntax layer moves their ranges
  as markers move (§8.3): both ends stay before an insertion, as
  flymake's overlays do with their default insertion types. So a buffer
  with thousands of diagnostics costs one pass over a vector per
  command, not thousands of markers.

**Display.**

- Faces are a redisplay layer between syntax highlighting and overlays
  (§13.3):
  - `flymake-error`: a wavy underline in `Red1`;
  - `flymake-warning`: a wavy underline in `deep sky blue`;
  - `flymake-note`: a wavy underline in `yellow green`;
  - `eglot-diagnostic-tag-unnecessary-face` (`shadow`) and
    `eglot-diagnostic-tag-deprecated-face` (`shadow`, struck through)
    for the diagnostic tags.
- The wavy underlines apply only where `(supports :underline (:style
  wave))` holds. On a terminal, Emacs 30 decides that from the terminfo
  entry's `Smulx` or `Su` capability, so noel reads those two
  capabilities from the entry for `TERM`. `tmux-256color`, foot,
  Alacritty, WezTerm and Ghostty have one; `xterm-256color` has
  neither. Elsewhere the faces inherit `error` and `warning`: bold
  `Pink` and bold `DarkOrange` text.
- On a terminal, `flymake-indicator-type`'s `auto` means margin
  indicators. A window showing the buffer gets a one-column left margin,
  with `‼` (in `compilation-error`) on the line where an error starts and
  `!` for a warning (`compilation-warning`) or note (`compilation-info`).
  The margin is new to noel's display (§13). It narrows the text area,
  so wrapping, truncation and column-based commands work in the
  narrower width, and it is blank on lines without diagnostics and on
  continuation rows.
- The mode line has flymake's lighter, ` Flymake[2 1]`: errors, then
  warnings, then notes, in compilation's faces. A zero count of notes is
  left out (`flymake-suppress-zero-counters` is `:warning`). Until the
  server's first report, `Flymake` is followed by `:Wait`.

**Navigation.**

- `M-x flymake-goto-next-error` and `flymake-goto-prev-error` move to
  the next diagnostic and show it in the echo area: `origin [code]:
  message`'s first line, as `flymake-diagnostic-format-alist` has it.
  They wrap around (`flymake-wrap-around`), and with `C-u` they skip
  notes. With nothing to go to they fail with `No more Flymake
  diagnostics`. As in
  `emacs -Q`, they have no keys; a config binds them.
- `M-x flymake-show-buffer-diagnostics` and
  `flymake-show-project-diagnostics` list the diagnostics in a table, in
  flymake's `*Flymake diagnostics for ...*` buffers, its column names in
  the header line. The columns are flymake's: File (a project's listing
  only, the file's name without its directory), Line, Col, Type,
  Origin, Code and the message's first line. A column no diagnostic has
  a value for is left out, and a missing value in one that stays is
  `-`. A file nobody visits has its column counted from 1, as eglot
  keeps the server's position. There, `RET` goes to one, `SPC` and
  `C-o` show it, and `n` and `p` (`next-error-this-buffer-no-select`)
  move while showing the source. Both buffers are `next-error` sources
  (§18), and that is how diagnostics reach `M-g n`: as in Emacs,
  `next-error` only walks them through a listing, from the line shown
  last, staying on the last or first line at either end. `C-u M-g n`
  counts from the first line, so it goes to the second, as flymake's
  `next-error-function` does.
- As flymake's documentation suggests, `next-error-function =
  "flymake-goto-next-error"` in a language's config (§27.10) makes
  `M-g n` move through the buffer's own diagnostics instead.

### 27.6 Documentation at point

A managed buffer has eldoc on (` ElDoc` in the mode line).

- When point has stayed put for `eldoc-idle-delay` (0.5 s), noel asks for
  what eglot's eldoc functions ask for: signature help when point is in
  a call's arguments, hover text, and the symbol's other occurrences
  (`textDocument/documentHighlight`). It adds flymake's diagnostic at
  point.
- A new round cancels earlier requests. The server, buffer, modification
  tick and position must still match when a reply arrives. A server
  returning `ContentModified` while indexing gets one retry under the
  same conditions. A failed request leaves the other answers available.
- The echo area shows them together, as `eldoc-documentation-compose`
  does, in eglot's order. It uses as many lines as
  `eldoc-echo-area-use-multiline-p` and `max-mini-window-height` allow,
  truncating as eldoc does.
- eldoc doesn't replace another message, and says nothing while the
  minibuffer is active.
- Reading a key clears its message. Before the key's command runs, the
  message shows again if the command is one after which eldoc speaks
  (`eldoc-message-commands`: motion and the like), and is forgotten
  otherwise (`eldoc-pre-command-refresh-echo-area`). So what a server
  answers while a command waits shows until the next key.
- The other occurrences of the symbol at point are shown in
  `eglot-highlight-symbol-face` (bold) until point leaves the symbol.
- `C-h .` (`display-local-help`, which eglot remaps to
  `eldoc-doc-buffer`) shows the whole text in `*eldoc*`: each item
  whole, three newlines apart. Before eldoc has found anything it fails
  with `ElDoc buffer doesn’t exist, maybe ‘M-x eldoc’ to produce one.`
  Outside a managed buffer, `C-h .` says `No local help at point`.
- `M-x eldoc` asks at once, and shows what comes in the echo area,
  whatever the last command, and in `*eldoc*`, which it displays.
- With no `gfm-view-mode` and `eglot-documentation-renderer` nil,
  `emacs -Q`'s eglot asks servers for plain text documentation
  (`eglot--accepted-formats`), and shows any Markdown one sends anyway as
  it is. So does noel.

### 27.7 Completion at point

`C-M-i` (`complete-symbol`, which runs `completion-at-point`) in a managed
buffer works as follows:

- It asks for `textDocument/completion` at point and completes the text
  before point among the answers. eglot's completion category uses its
  own style, `eglot--dumb-flex`, which keeps whatever the server sent
  (servers filter on their own) and only highlights the typed
  characters.
- A unique candidate is inserted. Several show `*Completions*` (§12)
  with each candidate's annotation (its detail, or else its kind), in
  `completion-in-region-mode`, which ends when point leaves the text
  being completed.
- Choosing a candidate applies the item's `textEdit`, replacing the
  whole symbol (`eglot-completion-replace-semantics`), and its
  `additionalTextEdits`, such as an import, in one undo group.
- noel advertises no snippet support, as eglot doesn't without yasnippet.
- Items are resolved (`completionItem/resolve`) only when their
  documentation or edits are needed.

Completing in an ordinary buffer is new to noel: today
`completion-at-point` only completes a shell command in the minibuffer.
`*Completions*` and the completion styles are shared with the minibuffer
(§12).

### 27.8 Refactoring and formatting

**Renaming.** `M-x refactor-rename` asks ``Rename `foo' to: ``, with
the symbol as the default that `M-n` inserts. It applies the server's
workspace edit as `refactor-apply-changeset` does. (eglot's names for
these commands, `eglot-rename`, `eglot-code-actions` and the
`eglot-code-action-*` ones, are obsolete aliases in Emacs 32, and noel,
having no obsolete commands, doesn't have them.)

- **Confirmation**, from `refactor-confirmation` (`((t . maybe-summary))`):
  edits only to files in buffers apply without a question. Edits to
  files that aren't visited are summarized first (``Change `FILE'``
  for each), asking yes or no. Declining changes nothing and says
  nothing more.
- **Versions**: edits for another version of a document than the
  buffer's fail as jsonrpc's errors do when nothing catches them,
  showing the error's data too.
- **Text edits** use the sending server's position encoding for every
  target file. They go through `Text::replace`, last to first, as one undo
  group per buffer. All targets in a text-only request are resolved
  before the first mutation. Validate writability, restrictions, versions,
  unsent changes, character boundaries and overlapping ranges. Check the
  buffer identity, modification tick and server after waits. Edited buffers
  stay modified until the user saves them.
- **File operations** (create, rename, delete) are done as refactor.el
  does them, renaming or killing the buffers that visit the files. A
  delete that would discard a modified buffer fails before deletion.
  Mixed requests preserve operation order. After a partial failure the
  error identifies the failed operation and the completed count.

**Code actions.**

- `M-x refactor` asks for the code actions at point, or in the region,
  sending the diagnostics there. With one action it runs it. With
  several it asks `Pick a refactoring (default X): `, the default being
  the action the server prefers. With none it fails: `No refactorings
  here`.
- `refactor-quickfix`, `refactor-organize-imports`, `refactor-extract`,
  `refactor-inline`, `refactor-rewrite` and `refactor-fix-all` ask only
  for their kind of action.
- An action's edit is applied as a rename's is. Declining the edit also
  cancels the action's command. An accepted action's command is
  run with `workspace/executeCommand`, and what it changes arrives as
  `workspace/applyEdit` requests, applied the same way.

**Formatting.**

- `M-x eglot-format-buffer` formats the buffer, and `M-x eglot-format`
  the region when it is active. The server's edits are applied last to
  first, as one undo group, so point, mark and window starts move with
  them, as formatter diffs do (D10).
- Where the server formats as you type (`documentOnTypeFormatting`),
  typing one of its trigger characters formats as eglot's
  `post-self-insert-hook` does. The client sends all pending changes
  for that server before asking it to format. It queues diagnostics,
  semantic tokens and inlay hints for those changes immediately after
  the formatting request, even if formatting fails.
  - If the request is still pending 500 µs after reading the key,
    display the local edit once. Bring syntax tree positions up to
    date for this frame and leave parsing to the regular redisplay.
    Skip the intermediate frame during keyboard macro execution or
    when replaying unread input.
  - The request stays synchronous. Apply the reply before the next
    command so undo covers both the keystroke and the formatting.
    The usual version check, timeout and `C-g` handling still apply.
- `format-on-save = { eglot = true }` in a language's config makes
  saving run `eglot-format-buffer` where a formatter would run (§19).
  `noel-format-timeout` and `C-g` cancel the save as they do for a
  formatter. A server error is shown and the unformatted text is saved.

### 27.9 Imenu, semantic tokens and inlay hints

- **Imenu**: when the server has `documentSymbolProvider`, `M-g i`
  completes over the server's document symbols, nested as `eglot-imenu`
  nests them, instead of noel's own index (§15.6), as eglot replaces
  `imenu-create-index-function`.
- **Semantic tokens**: Emacs 32's eglot turns
  `eglot-semantic-tokens-mode` on in every managed buffer whose server
  has `semanticTokensProvider`, rust-analyzer and clangd among them.
  Tokens get faces named `eglot-semantic-TYPE` and
  `eglot-semantic-MODIFIER`, which inherit font-lock faces from eglot's
  table (`function` → `font-lock-function-name-face`, `readonly` →
  `font-lock-constant-face`). They are a redisplay layer above
  tree-sitter highlighting (§15.4). They are asked for after changes are
  sent (`full/delta` where the server has it). Until the new ones arrive,
  the buffer shows tree-sitter's faces alone, where eglot repaints with
  its stale ones.
- **Inlay hints**: `eglot-inlay-hints-mode` is on likewise where the
  server has `inlayHintProvider`. Hints are asked for over the whole
  buffer whenever changes are sent, and when the server says they have
  changed (`workspace/inlayHint/refresh`, which eglot doesn't announce:
  it asks as jit-lock fontifies text, after a change or when the text is
  first shown, so a server's new hints wait for one of those). They are
  shown as display-only text before
  or after their positions,
  with the server's padding spaces, in `eglot-type-hint-face` or
  `eglot-parameter-hint-face` (both `shadow`; their smaller height means
  nothing on a terminal). Like eglot's overlays, a type hint is shown
  before the character at its position (a `before-string`, with the
  cursor before the hint) and any other after the character before it
  (an `after-string`, the cursor after it), or the other way round where
  that character is a newline. Each is display text over that one
  character, the mechanism Markdown's hidden markup uses (§13.4), so
  wrapping and the cursor work as for it; the hint's own characters are
  in its face. A hint over hidden text, or between two newlines, isn't
  shown. They count as screen columns for `C-n` and `C-p`, as Emacs's
  overlay strings do for `line-move-visual`; the terminal oracle is to
  confirm the details.
- `eglot-ignored-server-capabilities` turns any of these off, by
  capability name.

### 27.10 Configuration

```toml
# (add-hook 'go-ts-mode-hook #'eglot-ensure)
[language.go]
eglot-ensure = true

# (add-to-list 'eglot-server-programs
#              '(python-ts-mode "basedpyright-langserver" "--stdio"))
[language.python]
eglot-ensure = true
eglot-server-program = ["basedpyright-langserver", "--stdio"]

# (add-hook 'before-save-hook #'eglot-format-buffer nil t), in a hook
[language.rust]
format-on-save = { eglot = true }
next-error-function = "flymake-goto-next-error"

# (setq-default eglot-workspace-configuration '(:gopls (:staticcheck t)))
[eglot-workspace-configuration.gopls]
staticcheck = true

# '(go-ts-mode "gopls" :initializationOptions (:hints (...)))
[eglot-initialization-options.gopls]
hints = { parameterNames = true }

[settings]
eglot-autoshutdown = true
eglot-ignored-server-capabilities = ["inlayHintProvider"]
```

- **Settings** keep their Emacs names and defaults:
  `eglot-sync-connect`, `eglot-connect-timeout`, `eglot-autoreconnect`,
  `eglot-autoshutdown`, `eglot-send-changes-idle-time`,
  `eglot-events-buffer-size` (the size `eglot-events-buffer-config`
  holds), `eglot-extend-to-xref`, `eglot-ignored-server-capabilities`,
  `eglot-report-progress`, `eglot-completion-replace-semantics`,
  `eglot-advertise-cancellation`, `eglot-stay-out-of` (`flymake`,
  `eldoc`, `xref`, `imenu`, `refactor`), `jsonrpc-default-request-timeout`,
  `eldoc-idle-delay`, `eldoc-echo-area-use-multiline-p`,
  `flymake-indicator-type`, `flymake-wrap-around`,
  `flymake-suppress-zero-counters` and `refactor-confirmation`; and per
  language, `eglot-ensure`, `eglot-server-program` and
  `next-error-function`. Those that are seconds (`0.5`) are a settings
  kind of their own, kept as milliseconds.
- **`[eglot-initialization-options.PROGRAM]`**, by the server program's
  file name, is what `initialize` sends it as `initializationOptions`,
  as eglot's contacts carry them.
- **`eglot-workspace-configuration`** is sent as JSON, a section per
  server, both in answer to `workspace/configuration` and in
  `workspace/didChangeConfiguration` after connecting, as eglot sends
  them.
- **Project config** (`.noel.toml`, §20) may set `eglot-ensure`, a
  language's `eglot-server-program`, and
  `eglot-workspace-configuration` (where Emacs users put the last in
  `.dir-locals.el`). A server program runs a program, and workspace
  configuration can make a server run one (rust-analyzer's
  `cargo.buildScripts.overrideCommand`), so both need the project file
  trusted, as `compile-command` does. Without trust, the user config's
  values apply.
- **Starting a server runs project code**: rust-analyzer runs build
  scripts and proc macros, and gopls runs `go list`. As in Emacs,
  `eglot-ensure` in the user config accepts that for every project the
  user opens.

### 27.11 Watched files, and what is not in this design

**Watched files.** A server that registers
`workspace/didChangeWatchedFiles` is told of files created, changed or
deleted outside noel, as eglot tells it: every directory of the project's
files (`project-files`, so Git's ignores count), or under a pattern's base
directory, is watched. Linux uses inotify. On macOS each registration
has an FSEvents stream covering its roots. The editor filters events
by the selected directories and maps resolved paths back to project
names. It remembers directory entries so that repeated creation flags
on writes don't report a file as new again. On a rename it checks the
spelling on disk to catch case-only changes and follows a moved tree's
subdirectories. The stream thread checks new and moved project
directories against Git's ignores in batches.

Both platforms advertise the capability and watch newly created
directories too. A change one of the
registration's globs matches (eglot's glob syntax: `**/`, `*`, `?`,
`{a,b}`, `[a-z]`), with the kind of change it asks for, and to a file no
buffer the server manages visits, goes out as it comes. At most
`eglot-max-file-watches` (10000) directories are watched; past that, eglot's
warning, and the registration goes.

**Not in this design:**

- TCP and `:autoport` servers.
- More than one server per buffer (eglot has none either).
- Eglot's own `$/streamDiagnostics`.
- Call and type hierarchies.
- Code lens and inline completion.
- `refactor-suggestion-mode`'s indicator of available code actions.
- `xref-edit-mode` (`e`) in `*xref*`.

The client capabilities leave these out, so servers don't count on them.

### 27.12 Testing

- **A fake server**, `noel-fake-lsp`, makes sessions deterministic
  without real servers. It is a binary of `noel-core`
  (`src/bin/noel-fake-lsp.rs`, its code in `noel_core::testing::fake_lsp`),
  so that `noel-core`'s tests can run it (`CARGO_BIN_EXE_noel-fake-lsp`).
  - It plays a script: its answer to `initialize` (capabilities and
    position encoding), a canned answer for each request method,
    possibly built from the request's position, and notifications to
    send after given messages (diagnostics for version N after a
    `didChange`).
  - It applies every `didChange` to its own copy of each document.
  - It answers requests a test uses to look at it: `noel/barrier`
    (`null`, once everything before is handled), `noel/documents` (each
    open document's version, language id and text), `noel/received`
    (everything it received), `noel/send` (sends the client a message)
    and `noel/crash`.
- **Batch oracle** cases (§24.4) gain a `--- server` section, the
  script. The harness points `eglot-server-programs` at the fake server
  for the case's mode, starts eglot (`M-x eglot` with
  `eglot-sync-connect` t), and waits for it before typing the keys. A
  `<wait>` key sends `noel/barrier` and waits for its answer. jsonrpc's
  `:cancel-on-input` is turned off, as batch Emacs has no input to
  cancel a request with. The recording adds `server_text`, the text the
  server holds for the first file, which must equal the buffer's; the
  case directory's name, which eglot calls the project's, is written
  `<dir-name>`. noel runs the same scripts. This covers xref jumps and
  `*xref*`, renames and code actions, completion, formatting, diagnostic
  navigation and its messages.
- **Terminal oracle** cases (§24.5) with the fake server record the mode
  line, flymake's margin and faces, `*xref*` and `*Completions*`
  placement, eldoc's echo area, and inlay hints. They run with the
  harness's `TERM=xterm-256color`, where flymake falls back to colored
  text. One case under `tmux-256color` checks that the wavy underlines
  are used.
- **Synchronization property tests** (§24.2): random edit sequences on a
  buffer must produce change notifications that, applied to a string in
  each encoding, give the buffer's text, including after the change log
  overflows.
- **`noel-lsp` unit tests**: framing (split and merged frames, bad
  headers) and every type against JSON taken from the LSP specification.
- **Client capabilities**: `just lsp-oracle` records the capabilities
  the oracle Emacs's eglot sends (`tests/lsp/record.el`), and a test
  compares noel's with them, failing on any difference
  `tests/lsp/known-divergences.txt` doesn't list, and on a listed one
  that is gone.
- **`just lsp-smoke`**, outside `cargo test` (the `--ignored` tests of
  `crates/noel-core/tests/lsp.rs`), opens small projects with whichever of
  `rust-analyzer`, `gopls`, `zls`, and `typescript-language-server` are
  installed on `PATH`, and checks that `M-.`, diagnostics, documentation
  and completion work against them.
- **Latency**: a managed buffer keeps the budgets of §23. On the key path
  the client does only its change bookkeeping (O(log n) per edit). JSON
  is parsed on the reader thread, and diagnostics are moved once per
  command.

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
| eglot, flymake, xref, eldoc and refactor.el behavior quoted in §27 (2026-11-09) | Read from the snapshot's `eglot.el`, `flymake.el`, `xref.el`, `refactor.el`, `eldoc.el` and `jsonrpc.el`: the server table, `eglot-alternatives`, the mode-line constructs, the message texts, the position encodings offered, `willSaveWaitUntil`'s 0.5 s, the diagnostic version check and empty-range fallback, the faces, margin indicators on terminals, the semantic-token faces, and the inlay-hint and semantic-token modes being turned on when a buffer becomes managed. Not yet run in the oracle Emacs. |
| Wavy underlines on terminals | Emacs 30's `etc/NEWS.30` and `src/term.c`: styled underlines need terminfo's `Smulx` or `Su`. `infocmp -x` shows `Smulx` for `tmux-256color`, `foot`, `alacritty`, `wezterm` and `xterm-ghostty`, and neither for `xterm-256color`. |
| The batch harness runs eglot with the fake server (2026-11-09) | Emacs 30.1 (`/usr/bin/emacs`, not the oracle) ran `sql-mode` copies of nine `lsp-*` cases with `NOEL_ORACLE_ANY_EMACS=1`, and noel ran the same: they agreed but where Emacs 30.1's eglot differs from master's (the events buffer isn't renamed after the server, `M-.`'s identifier is `LSP identifier at point`, `eglot-format-buffer` says `[eglot] applying ...`). Waiting for a completion with `:cancel-on-input` read the end of stdin and exited, hence the harness's advice. Not committed: recordings come from the oracle Emacs only. |
| Batched `didChange` needs changes recorded at edit time (2026-11-09) | `crates/noel-text/tests/lsp_positions.rs`: rebuilding a batch from the change log failed once a later edit changed what an earlier one inserted; the changes `Text` keeps replay exactly in UTF-8, UTF-16 and UTF-32, across resets and overflow. |
| eglot, flymake, xref, eldoc and refactor.el, as the oracle Emacs runs them (2026-11-09) | The 78 `lsp-*` cases and `help-local-help-none`, recorded with the oracle Emacs, showed where noel had read the source wrong: point at an insertion a text edit makes moves past it (`replace-region-contents`); flymake's listing has Origin and Code columns, leaves out empty ones and keeps its column names in the header line; eglot's own messages curve their quotes; a declined changeset says nothing more, and eglot's give no change counts; `n` in a listing is `next-error-this-buffer-no-select`; an edit for a stale version shows jsonrpc's whole error; eglot's warnings are logged in `*Warnings*`; `C-h .` outside a managed buffer always answers. The harness needed two fixes of its own: `<wait>` lets the answers jsonrpc holds run, and the echo area is cleared before eldoc's buffer-local `pre-command-hook` reprints its message. |
| eglot against a real server (2026-11-09) | The oracle Emacs's eglot and noel ran on the smoke test's project with rust-analyzer 1.99.0. The capabilities eglot sent are those `tests/lsp/record.el` records; noel's asked for Markdown documentation, which rust-analyzer then sent it in code fences, and differed in seven smaller ways. `hel C-M-i` in `main` lists the same 21 candidates in both, so the smoke test chooses `helper` from them. eglot's eldoc also has `refactor-suggestion-mode`'s `M-x refactor: Inline ‘helper‘`, which noel leaves out (§27.11). |
