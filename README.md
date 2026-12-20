# noel

noel is a terminal editor in Rust with Emacs-compatible editing. Commands,
key dispatch and redisplay run in Rust. Configuration is TOML. The name
stands for "NO Emacs Lisp". You can run noel without Emacs or a Lisp runtime.

The [command inventory](docs/commands.md) lists the available commands,
global bindings and differences from the pinned GNU Emacs. The reference
profile is [terminal Emacs with a clean configuration](docs/design.md#23-compatibility-target-emacs--q-with-tree-sitter-modes)
and selected tree-sitter modes. The [batch](tests/oracle/known-divergences.txt)
and [terminal](tests/oracle-tty/known-divergences.txt) lists explain intentional
differences. Emacs Lisp is used for development comparisons only. The
executable includes Tree-sitter and native grammar code.

## Why bother?

An Emacs-like editor without Elisp feels like a contradiction. For most
people, runtime extensibility through Elisp is *the* defining feature of
Emacs.

However, in a world with coding agents, maybe Elisp is not as critical
anymore. Language modes, commands, and other features can be written
directly in Rust, and everyone can have their own bespoke editor through
compile-time rather than runtime extension. In return, you get fast startup,
a self-contained binary with tree-sitter and LSP ready out of the box, and a
plain TOML config, all while keeping the Emacs editing model intact.

## Features

- **Emacs editing model**: buffers, split windows, the kill ring,
  Emacs-style linear undo (including `undo-redo` and `undo-in-region`),
  transient mark and shift selection, narrowing, registers, rectangles,
  prefix arguments, keyboard macros, minibuffer completion, `M-x`, and
  `C-h` help.
- **Search and replace**: `isearch` (`C-s`/`C-r`) with Emacs regex syntax
  including `\1`–`\9` backreferences, `query-replace` (`M-%`),
  `query-replace-regexp` (`C-M-%`), and line commands
  (`flush-lines`, `keep-lines`, `how-many`). Use `M-s o` for matching
  lines in a buffer and `C-x p g` for project-wide regexp search.
- **Dired** opens local directories with `noel .` or `C-x d`. Jump to the
  current file with `C-x C-j`. Mark files with `m`, then copy (`C`), rename
  (`R`), search (`A`), or query replace (`Q`). Flag files with `d` and
  confirm deletion with `x`. See the [keys and limits](docs/design.md#176-dired).
- **Tree-sitter modes**: syntax highlighting (with overridable highlight
  queries), indentation, comments, paren matching, filling (`M-q`), `imenu`
  (`M-g i`), and structural motion (sexps, lists, defuns).
  - *Systems and application*: Go (including `go.mod` and `go.work`), Rust,
    C, C++, C#, Zig, Odin, Swift, Dart, Java, Kotlin (including `.kts`),
    Scala (including `.sc` and `.sbt`), Clojure (including `.cljs`,
    `.cljc`, `.edn`, `.bb`), Haskell, OCaml (`.ml` and `.mli`), Erlang,
    Elixir, Gleam, Python, Lua, Ruby, TypeScript/TSX, JavaScript, GLSL,
    WGSL/WESL.
  - *Web*: CSS and SCSS (with inline color swatches and format cycling),
    HTML, MHTML (HTML with embedded JavaScript/JSDoc and CSS), PHP
    (including PHPDoc and embedded HTML), HEEx (including Elixir
    expressions and `~H` templates in Elixir), ERB with embedded Ruby, and
    Astro, Vue and Svelte components with JavaScript, TypeScript, CSS and
    SCSS.
  - *Data, config, and docs*: JSON (including JSONC and JSON Lines), YAML,
    TOML (including `Cargo.lock`), XML/SVG, GraphQL, Prisma, CUE, Rego,
    SQL, Protobuf (and its text format), Markdown, LaTeX, Typst, diffs.
  - *Build, infra, and tooling*: shell (Bash including `.zshrc`, Fish,
    Nushell), Makefiles, CMake, Bazel/Starlark, Nix, Terraform/HCL,
    Dockerfiles, justfiles, tree-sitter queries.
  - SQL highlighting inside strings in Go, Rust, JavaScript, TypeScript,
    TSX, Python, Ruby, PHP and Elixir.
- **Markdown** supports read-only viewing, outline navigation, CSV and TSV
  table conversion and export, and `M-.` in fenced code with a running
  language server for the block.
- **Language servers (`eglot`)**: start manually (`eglot`) or automatically
  per language; cross-references (`xref`, `M-.`/`M-?`), push and pull
  diagnostics (`flymake`), echo-area documentation (`eldoc`), completion at
  point (`C-M-i`), code actions and rename (`refactor`, `refactor-rename`),
  LSP formatting (`eglot-format-buffer`), semantic tokens, and inlay hints.
- **Development workflow**: format-on-save (external formatter or LSP,
  applied as a minimal diff), `compile` with error navigation (`next-error`),
  project commands (`C-x p`), `diff-buffer-with-file`, and shell commands
  (`M-!`, `M-|`, `M-&`). Asynchronous commands use a PTY for output when
  available. Set `process-connection-type = false` under `[settings]`
  to use pipes.
- **Terminal**: truecolor/256-color support, automatic light/dark background
  detection (OSC 11), kitty keyboard protocol, bracketed paste, clipboard
  sync (OSC 52), and scroll-region rendering for minimal redraws.
- **Crash safety**: periodic auto-save and emergency saves on signals or
  panics, with recovery via `recover-this-file`.

## Status and non-goals

noel is usable as a daily terminal editor on Unix-like systems. LSP file
watching uses inotify on Linux and FSEvents on macOS. Phases 0 through 6
and the LSP client (`eglot`) from phase 7 are implemented; see
[docs/roadmap.md](docs/roadmap.md) for the remaining backlog.

Deliberate non-goals ([design §2.2](docs/design.md#22-non-goals)):

- Emacs Lisp, Emacs packages, and package management.
- GUI frames, menus, and mouse support.
- Encodings other than UTF-8, bidirectional text, and input methods.
- Backup (`file~`) and lock (`.#file`) files.
- Org, TRAMP, VC, `M-x shell`, `M-x grep`, and bookmarks.

## Building

Requires Rust 1.96+ ([rust-toolchain.toml](rust-toolchain.toml) pins 1.99.0
for `rustup`), a C compiler for the bundled tree-sitter grammars, and
optionally [just](https://github.com/casey/just).

Install or build a release binary:

```sh
cargo install --path crates/noel   # build and install into ~/.cargo/bin
cargo build --release              # release binary in target/release/noel
just dist                          # stripped binary in target/dist/noel
just deb                           # Debian package in target/dist
just rpm                           # RPM package in target/dist
```

`just dist` also keeps debug info in `target/dist/noel.dSYM` on macOS
(using Xcode Command Line Tools), or `target/dist/noel.debug` on Linux
(using `objcopy` from GNU binutils).

`just deb` and `just rpm` package that same stripped binary into
`target/dist`, with
[cargo-deb](https://github.com/kornelski/cargo-deb) and
[cargo-generate-rpm](https://github.com/cat-in-136/cargo-generate-rpm),
which they install into `target/tools`. `just deb` also needs
`dpkg-shlibdeps` from `dpkg-dev`. `just deb 2` and `just rpm 2` set the
package's revision, which is 1 by default. The packages need at least the
glibc version the binary was linked with.

Development commands:

```sh
just build                         # debug build of the workspace
just run FILE                      # run the debug build
just check                         # formatting, clippy, layering, and tests
just                               # list all recipes
```

## Usage

```sh
noel [-nw] [-q|-Q] [+LINE[:COL]] [FILE...]
noel --check-config
noel [-q|-Q] --print-settings
noel [-q|-Q] --health [FILE]
noel --version
```

With no files, noel opens `*scratch*`.

- `+LINE[:COL]` opens the next file argument at that line (and optional
  column).
- `-nw` is accepted as a no-op so noel can replace `emacs -nw` in aliases or
  `$EDITOR`.
- `-q` / `-Q` starts without loading the user config.
- `--check-config` validates the user config and exits.
- `--print-settings` prints effective settings (combine with `-Q` for
  built-in defaults).
- `--health FILE` reports the file's mode, grammar, highlight query
  overrides, configuration and trust, and server and formatter paths.
  Omit `FILE` to check all languages in the current directory. This runs
  no project commands. Missing optional tools are informational. Config
  or query problems give a nonzero exit status.
- `--version` prints the version and exits.

## Configuration

Built-in defaults follow the
[reference profile](docs/design.md#23-compatibility-target-emacs--q-with-tree-sitter-modes) for `emacs -Q`,
so your config only needs the settings an `init.el` would change. User
configuration lives at `$XDG_CONFIG_HOME/noel/config.toml` (defaulting to
`~/.config/noel/config.toml`) and uses Emacs's setting and command names
([design §20](docs/design.md#20-configuration),
[§27.10](docs/design.md#2710-configuration)):

```toml
[settings]
fill-column = 76
indent-tabs-mode = false
use-short-answers = true
scroll-conservatively = 9999

[aliases]
qrr = "query-replace-regexp"

[keys.global]
"C-c c" = "compile"

[keys.prog-mode-map]
"C-c i" = "indent-region"

[keys.rust]
"C-c c" = "format-buffer"
"C-c i" = false          # unbind in Rust, including inherited bindings

[disabled-commands]
upcase-region = false   # enable a command Emacs disables by default

[language.go]
eglot-ensure = true     # start the language server automatically
format-on-save = { command = ["goimports"], quiet = true }

[language.rust]
eglot-ensure = true
format-on-save = { eglot = true }

[faces]
font-lock-comment-face = { fg = "chocolate1" }
```

Use `[keys.NAME]` for a named map, a mode such as `rust-ts-mode`, or
a language such as `rust`. Mode overrides take priority over the mode's
shared map. `C-h k` shows the binding and its source. `--check-config`
reports duplicate keys and prefix conflicts.

- **Project config**: a `.noel.toml` in a project directory sets per-project
  buffer settings, `compile-command`, formatters, and language servers.
  Settings that run external commands prompt once for trust before
  executing.
- **Migrating from Emacs**: from a repository checkout, `just config-diff`
  compares your `config.toml` against `~/.emacs.d` (requires the oracle
  Emacs at `/opt/bin/emacs`).
- **Highlight query overrides**: place custom queries under
  `$XDG_CONFIG_HOME/noel/queries/<lang>/` to override built-in queries
  without rebuilding, and reload them with `M-x noel-reload-queries`.

## Compatibility and testing

GNU Emacs (at the master commit pinned in
[third_party/emacs-version.txt](third_party/emacs-version.txt)) is the
behavioral specification. Because noel is MIT-licensed, no Emacs code is
copied or translated ([design §4](docs/design.md#4-reference-material));
instead, compatibility is verified against Emacs's observable behavior.

Differential tests run the same key sequences and inputs against the pinned
Emacs build (the "oracle"), commit the expected results, and check that noel
matches ([design §24](docs/design.md#24-testing)):

- **Batch cases** (`tests/oracle/`): buffer state, point, mark, kill ring,
  and echo-area messages.
- **Terminal screen cases** (`tests/oracle-tty/`): full pseudo-terminal
  display output.
- **Specialized recordings**: regex search, compilation error parsing, and
  syntax highlighting.
- **Differential fuzzing** (`just oracle-fuzz`): random key sequences run
  live against both noel and Emacs.

`cargo test` and `just check` use the committed expectations and run
without Emacs. Install the pinned build with `just install-emacs` for
live comparisons. Use `just oracle` and `just oracle-tty` to update
recordings, `just oracle-startup` to compare both programs directly in a
terminal, and `just command-inventory` to refresh the global key survey
and command list. The differential fuzzers also use the pinned build.

`just release-pty` runs the release binary against portable terminal
recordings, as CI does. `just release-pty-live` includes live comparisons.
[Testing and coverage](docs/testing-coverage.md) explains how to reproduce
the runs and read the [command coverage](docs/command-coverage.md) report.
The [extended campaign](tests/oracle/campaign.md) records differential
fuzzing results by language and workflow.
The [performance measurements](docs/performance.md) include keystroke
latency budgets and steps to compare revisions.

## Documentation

- [docs/design.md](docs/design.md): architecture and behavior specification.
- [docs/roadmap.md](docs/roadmap.md) tracks phases and milestones.
- [docs/commands.md](docs/commands.md) lists supported commands and keys.
- The [compatibility review](docs/compatibility-review.md) describes the
  baseline. The [follow-up](docs/compatibility-status.md) records what
  changed, the checks and remaining differences.
- [AGENTS.md](AGENTS.md): conventions for working on the code.

## License

MIT; see [LICENSE](LICENSE).
