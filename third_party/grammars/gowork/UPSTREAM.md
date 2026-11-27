# gowork

- Upstream: https://github.com/omertuc/tree-sitter-go-work
- Commit: `949a8a470559543857a62102c84700d291fc984c` (2022-10-04)
- License: MIT (`LICENSE`)
- Copied: `grammar.js`, `corpus/` (as `test/corpus/`), `queries/`,
  `LICENSE`. Added `tree-sitter.json` for tree-sitter CLI 0.27; the
  parser is regenerated with `just grammars`.

Upstream has no published crate on crates.io, predates Go 1.21's
`toolchain` and Go 1.23's `godebug` directives, and was built for an
older tree-sitter ABI.

## noel's changes

Checked against Go's own parser (`go work edit -json`, Go 1.26): every
form below is one Go accepts.

- **`toolchain`** (Go 1.21): `toolchain_directive` with `toolchain_name`.
  Test: `toolchain.txt`.
- **`godebug`** (Go 1.23), alone or in a block: `godebug_directive`,
  `godebug_spec` with `key` and `value`. Test: `godebug.txt`.
- **The end of the file** ends the last line, which Go accepts without a
  newline: a new external scanner, `src/scanner.c`, gives the end of a line
  (`_newline`), a newline or the end of the file. Test: `noel.txt`.
- **Empty blocks on one line**, `use ()` and `replace ()`: blocks go
  through a helper, `block()`, and `_identifier` excludes `(`, `)`,
  quotes, and `//` so `()` isn't read as a path and comments without
  spaces after `//` stay comments, while single-character (`.`) and
  absolute (`/abs/path`) paths still parse. Test: `noel.txt`.
- **Quoted `file_path`**: Go accepts quoted directory paths in `use` and
  `replace` (`use "./my mod"`), so `file_path` uses `_string_or_ident`.
  Test: `noel.txt`.
- **Highlights**: `toolchain` and `godebug` are keywords; `godebug_key`
  and `godebug_value` get captures.
