# kotlin

- Upstream: https://github.com/tree-sitter-grammars/tree-sitter-kotlin
- Commit: `3dea6dfa9c0129deb7c4315afbda806c85c41667` (2025-01-16), whose
  grammar is that of the `v1.1.0` tag and the `tree-sitter-kotlin-ng`
  1.1.0 crate
- License: MIT (`LICENSE`)
- Copied: `grammar.js`, `src/scanner.c`, `test/corpus/`, `LICENSE`,
  `tree-sitter.json`. There are no queries. The parser is regenerated
  with `just grammars`.

Upstream has had no commits since. It fails to parse 98 of the 3,735
Kotlin files of ktor and kotlinx.coroutines (2026-12), and those files
held most of the lines noel indented wrongly. With the changes below, all
of them parse.

## noel's changes

Kotlin 2 syntax:

- **Context parameters**, `context(a: A) fun f()`, among a declaration's
  `modifiers`, and `context(A) () -> B` in a `function_type`, as
  `context_parameters`. The scanner looks past the parentheses for a
  declaration or a function type, so that `context` is a name anywhere
  else, as in `context(a) { ... }`.
- **`when` guards**, `is A if a.b -> ...`, as `when_guard`.
- **Multi-dollar strings**, `$$"..."` and `$$"""..."""`, whose `$$` is a
  `string_prefix`. The scanner keeps how many dollars an interpolation
  takes, for each string it is inside.

Where a line or statement ends (the scanner's semicolons):

- A `get(...)` or `set(...)` after a property is an accessor only with a
  body after its parentheses; `get("/") { ... }` is a call.
- An annotated or modified accessor on its own line isn't taken for a
  trailing lambda's annotation (the empty token `_accessor`).
- A line starting with `+`, `-` or `::` starts a statement.
- A primary constructor's modifiers and annotations can be on its own
  line, after the class's name.
- The last member of a body can have the `}` on its line.

Statements and expressions:

- A `for` or `while` has a body, so one on the next line is inside the
  loop; upstream ends the loop at the `)`. Loops can have annotations and
  be the body of an `if` statement. (As the body of any `if`, they make
  the parser three times the size.)
- An annotation's arguments come right after its name, so `@A(b)` over a
  declaration isn't an annotated `(b)`.
- `(f)(a)` at the start of a lambda is a call, not a parameter.
- `suspend` and `dynamic` are names where they aren't modifiers or types,
  and `enum` and the like can name an enum's entry.
- `suspend (() -> A)` and `A?::b`.
- The hard keywords are reserved, so `while (a) { }` is never a call.

Strings:

- `$name` and `$this` in a `"..."` string are an `interpolation`, and
  `A` is an `escape_sequence`; upstream takes both for text.
- A multiline string can end in more than four quotes, the last three of
  which close it.
- Recovering from an error, the scanner doesn't take the rest of the file
  for a multiline string.

Tests: `test/corpus/noel.txt`.
