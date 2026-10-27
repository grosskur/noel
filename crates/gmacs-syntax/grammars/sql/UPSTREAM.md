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

Checked against Postgres's parser (libpg_query, Postgres 18, through
`pglast`) and SQLite 3.46: every form below is one that at least one of
them accepts, which `just sql-referee` checks for each test in
`gmacs.txt`. With them, all of the author's SQL files parse.

- **`CHECK` takes any expression**, not only a binary one:
  `CHECK (m BETWEEN 0 AND 1440)`, `CHECK (k = 'global'::text)`.
- **`COLLATE` among a column's constraints**, `UNIQUE COLLATE NOCASE`
  (SQLite; Postgres takes it right after the type).
- **`AUTOINCREMENT`** (SQLite) as well as `AUTO_INCREMENT` (MySQL), as
  the same `keyword_auto_increment`.
- **SQLite triggers**: the timing is optional, `WHEN` takes an expression
  without parentheses, and the body is `BEGIN statements END` (a `block`).
  `WHEN` moved out of the repeated clauses, as it's the last one, so a
  Postgres trigger's `WHEN (...)` is now a `parenthesized_expression`.
- **SQLite's conflict clause**, `INSERT OR IGNORE`, `UPDATE OR ROLLBACK`
  and the like: `_sqlite_or_conflict`, with new `keyword_abort` and
  `keyword_fail`, which `queries/highlights.scm` lists as keywords.
- **`ON CONFLICT` with a target**, which Postgres requires for `DO
  UPDATE`: `(columns) [WHERE ...]` or `ON CONSTRAINT name`. Upstream
  takes only `ON CONFLICT DO ...`.

Tests: `test/corpus/gmacs.txt`.
