# textproto

- Upstream: https://github.com/PorterAtGoogle/tree-sitter-textproto
- Commit: `568471b80fd8793d37ed01865d8c2208a9fefd1b` (2024-10-16)
- License: ISC (`LICENSE`)
- Copied: `grammar.js`, `queries/`, `LICENSE`. Upstream has no tests and
  no `tree-sitter.json`. The parser is regenerated with `just grammars`.

Upstream publishes no crate. `tree-sitter-textproto` on crates.io is
another project's copy, which adds that project's own syntax (field
numbers as names, `#@` annotations) to the text format.

## noel's changes

Checked against the text format's specification
(https://protobuf.dev/reference/protobuf/textformat-spec/). Tests:
`noel.txt`.

- **An empty file**, or one of only comments: the root is `document`,
  any number of fields. Upstream had two rules named `message`, and
  JavaScript kept the second, `repeat1`.
- **Brackets are plain tokens**, `{` `}` `[` `]` `<` `>`, where upstream
  had named nodes (`open_squiggly`), as noel's indentation expects and
  every other grammar has them.
- **Escapes**: `string_escape` is one token, with `\\`, which upstream
  left out, so that `"a\\"` ran on to the next quote; `\U0010FFFF`, which
  upstream gave seven digits; and all the digits of an octal or hex
  escape, of which upstream took one.
- **Strings**: text and escapes are immediate tokens, so a space or a
  `#` after an escape is the string's.
- **Floats**: `float` is one token, with its exponent and `f` suffix,
  which upstream lost to `identifier`: `1e5`, `1.5f` and `10f` were
  errors. `float_lit`, `exp`, `oct` and `hex` are gone.
- **Signs**: `number` takes one optional `-` before any kind of number.
- **Queries**: `highlights.scm` and `indents.scm` name the plain
  brackets, and `>` closes a message as `}` does.
