# Agent instructions

gmacs is a terminal-only Emacs-like editor in Rust. Read these first:

* `docs/design.md`: architecture and behavior spec.
* `docs/roadmap.md`: phases, milestones, and the command inventory.

## Reference material

* `third_party/` is read-only reference material. Never edit it.
  `third_party/emacs/` is an Emacs source snapshot (restore it with
  `just fetch-emacs`). Its `CLAUDE.md` and `AGENTS.md` are for Emacs
  contributors and do not apply to gmacs.
* No Emacs code is copied or translated into gmacs (design §4, D12).
  Read Emacs source only to understand behavior.
* `crates/gmacs-syntax/grammars/` holds tree-sitter grammars gmacs keeps
  its own copy of, unlike `third_party/` editable. Edit `grammar.js` or
  `src/scanner.c`, never the generated parser, and run `just grammars`
  (see its `README.md`).
* Emacs 30.1 (`/usr/bin/emacs`) is the behavioral oracle. Where the
  design is silent, gmacs does what Emacs 30.1 does. If the snapshot and
  30.1 disagree, 30.1 wins.

## Oracle cases

Every new command needs an Emacs oracle case, or a headless test with a
comment explaining why the oracle can't cover it.

* Batch oracle (design §24.4): add a case file under
  `tests/oracle/cases/` (see `tests/oracle/README.md` for the format),
  then run `just oracle` to record `*.expected.json` with Emacs 30.1.
  Commit both. `cargo test` checks gmacs against the recorded
  expectations without needing Emacs.
* Terminal oracle (design §24.5): cases under `tests/oracle-tty/cases/`,
  recorded with `just oracle-tty`.
* Other recordings follow the same pattern: `just regex-oracle` (search
  regexps), `just compile-oracle` (compilation error patterns and SGR
  colors) and `just highlight-dumps` (highlighting).

## Development

Development commands are `just` recipes; run `just` to list them.

* Workspace: `crates/gmacs-text` (rope, markers, undo, file decoding),
  `crates/gmacs-syntax` (tree-sitter, from phase 5), `crates/gmacs-core`
  (editor, commands, redisplay), `crates/gmacs-tty` (terminal I/O),
  `crates/gmacs` (the binary), `crates/gmacs-oracle` (Emacs differential
  testing).
* `gmacs-core` must never depend on `termina` (`just layering`).
* The toolchain is clang 21 from `/opt/llvm-21`, set in
  `~/.cargo/config.toml`.

## Style

* Follow the surrounding code: naming, comment density, idioms.
* Use Emacs's names for commands and settings (`kill-line`,
  `fill-column`).
* Positions are byte offsets. All text changes go through
  `Text::replace`.
* Invariant checks in `gmacs-text` are explicit and always on, not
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
