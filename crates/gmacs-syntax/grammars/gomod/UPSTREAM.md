# gomod

- Upstream: https://github.com/camdencheek/tree-sitter-go-mod
- Commit: `2e886870578eeba1927a2dc4bd2e2b3f598c5f9a` (2025-10-22)
- License: MIT (`LICENSE`)
- Copied: `grammar.js`, `test/corpus/`, `queries/`, `LICENSE`,
  `tree-sitter.json`. The parser is regenerated with `just grammars`.

The published crate, `tree-sitter-gomod` 1.0.1, is built for tree-sitter
0.20 and predates the `tool` and `ignore` directives, which upstream has
since added.

## gmacs's changes

Checked against Go's own parser (`go mod edit -json`, Go 1.26): every
form below is one Go accepts.

- **`godebug`** (Go 1.23), alone or in a block: `godebug_directive`,
  `godebug_spec` with `key` and `value`. Test: `godebug.txt`.
- **The end of the file** ends the last line, which Go accepts without a
  newline: a new external scanner, `src/scanner.c`, gives the end of a line
  (`_newline`), a newline or the end of the file. Test: `gmacs.txt`.
- **Empty blocks on one line**, `require ()`: blocks go through a helper,
  `block()`, and a module path, version or file path can't start with
  `(`, which made `()` a module path. Test: `gmacs.txt`.
- **Highlights**: `tool`, `ignore` and `godebug` are keywords;
  `godebug_key` and `godebug_value` get captures.
