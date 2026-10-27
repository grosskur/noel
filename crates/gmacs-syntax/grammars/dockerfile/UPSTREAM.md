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

Checked against BuildKit's own parser (moby/buildkit v0.34.1,
`frontend/dockerfile/parser` and `instructions`), which `docker build`
uses: every form below is one it accepts, split into instructions as it
splits them.

- **Trailing spaces end a line.** Whitespace, an extra, could take the
  newline after spaces, so `COPY app /code/app ` didn't end. Instructions
  now end with `_newline`, the spaces, the newline, and any blank lines and
  indentation after it, with lexical precedence over whitespace.
- **An indented line is a new instruction**, as BuildKit has it (it
  ignores leading whitespace); whitespace used to join it to the previous
  instruction. Same change.
- **The end of the file** ends the last instruction, without a newline
  and even after a line continuation: a new external token in
  `src/scanner.c`, `_eof`.
- **Blank lines after a line continuation** are skipped, as BuildKit
  skips them: `line_continuation` and `required_line_continuation` take
  them, the latter with lexical precedence so that a plain `\` and newline
  is still it rather than the extra.
- **`ARG` with several names**, `ARG A=1 B C`: `_arg_spec`, repeated.
- **Flags without values**, `COPY --link --parents`: `param`'s value is
  optional.
- **Legacy `ENV name value`** takes the rest of the line as the value:
  `_spaced_env_value`.

Tests: `test/corpus/gmacs.txt`.

## Not supported

- `# escape=` with a backtick (Windows containers): line continuations are
  always `\`. Supporting another escape character would make the
  continuation, shell fragment and string tokens depend on a directive at
  the top of the file.
