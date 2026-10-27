# sql

- Upstream: https://github.com/derekstride/tree-sitter-sql
- Commit: `7b51ecda191d36b92f5a90a8d1bc3faef1c7b8b8` (2025-10-01), the
  `v0.3.11` tag, which the `tree-sitter-sequel` 0.3.11 crate is built from
- License: MIT (`LICENSE`)
- Copied: `grammar.js`, `src/scanner.c`, `test/corpus/`, `queries/`,
  `LICENSE`, `tree-sitter.json`. The parser is regenerated with `just
  grammars`.

The crate works with tree-sitter 0.27; the grammar is vendored so that
gmacs can change it.

Upstream's `main` was not taken. At `987a64a` (2026-10-17) its parser has
31,142 states to 0.3.11's 17,329: 43 MB of C rather than 17 MB, and about
9 MB more in the gmacs binary, almost all from T-SQL `WHILE` blocks
(`4ef3dc9`). It parses none of the author's SQL files that 0.3.11 can't.
When updating, look at the size again: the newer grammar is split across
`grammar/`, which then has to be copied too.

## gmacs's changes

None yet.
