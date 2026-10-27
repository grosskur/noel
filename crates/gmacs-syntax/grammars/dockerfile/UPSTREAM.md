# dockerfile

- Upstream: https://github.com/camdencheek/tree-sitter-dockerfile
- Commit: `971acdd908568b4531b0ba28a445bf0bb720aba5` (2025-01-12)
- License: MIT (`LICENSE`)
- Copied: `grammar.js`, `src/scanner.c`, `test/corpus/`, `queries/`,
  `LICENSE`, `tree-sitter.json`. The parser is regenerated with `just
  grammars`.

The published crate, `tree-sitter-dockerfile` 0.2.0, is built for
tree-sitter 0.20. Upstream already has heredocs, `RUN --mount` and
parser-directive comments.

## gmacs's changes

None.
