# Agent instructions

noel is a terminal-only Emacs-like editor in Rust. Read these first:

* `docs/design.md`: architecture and behavior spec.
* `docs/roadmap.md`: phases, milestones, and the command inventory.

## Reference material

* `third_party/emacs/` is a read-only Emacs source snapshot (restore it
  with `just fetch-emacs`). Never edit it. Its `CLAUDE.md` and
  `AGENTS.md` are for Emacs contributors and do not apply to noel.
* No Emacs code is copied or translated into noel (design §4, D12).
  Read Emacs source only to understand behavior.
* `third_party/grammars/` holds vendored tree-sitter grammars (each its
  own path crate), which unlike `third_party/emacs/` are editable. Edit
  `grammar.js` or `src/scanner.c`, never the generated parser, and run
  `just grammars` (see its `README.md`).
* The oracle Emacs (`/opt/bin/emacs`) is the behavioral oracle: GNU
  Emacs master at the commit pinned in `third_party/emacs-version.txt`,
  the same commit as the snapshot, built by `just install-emacs` with
  the tree-sitter library noel links. Where the design is silent, noel
  does what the oracle Emacs does.

## Oracle cases

Every new command needs an Emacs oracle case, or a headless test with a
comment explaining why the oracle can't cover it.

* Batch oracle (design §24.4): add a case file under
  `tests/oracle/cases/` (see `tests/oracle/README.md` for the format),
  then run `just oracle` to record `*.expected.json` with the oracle Emacs.
  Commit both. `cargo test` checks noel against the recorded
  expectations without needing Emacs.
* Terminal oracle (design §24.5): cases under `tests/oracle-tty/cases/`,
  recorded with `just oracle-tty`.
* Fuzzers (design §24.9): `just fuzz` types random keys at the headless
  editor and fails on a panic or a hang; `just oracle-fuzz` types them
  at noel and at the oracle Emacs and reports where the two differ. Run
  both after changing a command. A finding gets an oracle case with its
  fix, or a headless test where no oracle can see it.
* Other recordings follow the same pattern: `just regex-oracle` (search
  regexps), `just compile-oracle` (compilation error patterns and SGR
  colors), `just highlight-dumps` (highlighting) and `just lsp-oracle`
  (eglot's client capabilities).

## Development

Development commands are `just` recipes; run `just` to list them.

* Workspace: `crates/noel-text` (rope, markers, undo, file decoding),
  `crates/noel-syntax` (tree-sitter, from phase 5), `crates/noel-core`
  (editor, commands, redisplay; its `noel-fake-lsp` binary is the
  scripted language server tests use), `crates/noel-lsp` (the LSP
  protocol and server processes), `crates/noel-tty` (terminal I/O),
  `crates/noel` (the binary), `crates/noel-oracle` (Emacs differential
  testing).
* `noel-core` must never depend on `termina` (`just layering`).
* The toolchain is clang 21 from `/opt/llvm-21`, set in
  `~/.cargo/config.toml`.

## Style

* Follow the surrounding code: naming, comment density, idioms.
* Use Emacs's names for commands and settings (`kill-line`,
  `fill-column`).
* Positions are byte offsets. All text changes go through
  `Text::replace`.
* Invariant checks in `noel-text` are explicit and always on, not
  `debug_assert!`.

## Commit descriptions

* Never add a `Co-Authored-By` field to commit descriptions.
* Never add a `Claude-Session` field to commit descriptions.
* Wrap commit description lines at 70 characters.

## Validation

* Run `just test` for full workspace validation.
* Run `just fmt --check` before every commit and fix anything it reports.
* `just check` runs `fmt-check`, `lint` (clippy with warnings as
  errors), `layering` and `test` together.
