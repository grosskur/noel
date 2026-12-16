# phpdoc

- Upstream: https://github.com/claytonrcarter/tree-sitter-phpdoc
- Commit: `12d50307e6c02e5f4f876fa6cf2edea1f7808c0d` (2025-12-17)
- License: MIT (`LICENSE`)
- Copied: `grammar.js`, `src/scanner.c`, `test/corpus/`, `LICENSE`.
  The parser is regenerated with `just grammars`.

Upstream's Rust bindings require tree-sitter 0.20.

## noel's changes

The grammar loads its PHP rules from the tree-sitter-php crate through
`NOEL_PHP_GRAMMAR`. PHP 0.25 uses reserved word sets in names. PHPDoc
allows any name there and keeps the case sensitivity of primitive type
names from the upstream grammar's PHP 0.23 dependency.
