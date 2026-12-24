# noel

A terminal editor that works like Emacs, without the Lisp. noel is written
in Rust, configured in TOML, and ships as one binary with tree-sitter and
LSP support built in. The name stands for "NO Emacs Lisp".

Elisp is what makes Emacs extensible, but with coding agents you can write a
mode or command directly in Rust and compile your own editor. In return you
get fast startup, a plain config file, and the Emacs editing model intact.

## Install

You need Rust 1.96 or later and a C compiler. From a checkout:

```sh
cargo install --path crates/noel   # installs into ~/.cargo/bin
noel FILE
```

To build a stripped binary, a Debian package or an RPM, see
[Building and packaging](docs/packaging.md).

## Features

- **Emacs editing**: kill ring, linear undo, registers, rectangles, keyboard
  macros, `M-x` and `C-h` help
- **Search and replace**: `isearch`, `query-replace` and `occur` with Emacs
  regexps, plus project-wide search
- **Tree-sitter modes**: highlighting, indentation, filling, `imenu` and
  motion by expression or function
- **Language servers**: `eglot`-style navigation, diagnostics, completion,
  rename and formatting
- **Projects**: Dired, `compile` with error navigation, shell commands and
  format-on-save
- **Terminal**: truecolor, light and dark background detection, the kitty
  keyboard protocol and clipboard sync
- **Crash safety**: auto-save and emergency saves, recovered with
  `recover-this-file`

The [usage guide](docs/usage.md) has the keys and details, and the
[command inventory](docs/commands.md) lists every command.

## Languages

- **Systems and application**: C, C++, C#, Clojure, Dart, Elixir, Erlang,
  Gleam, GLSL, Go, Haskell, Java, JavaScript, Kotlin, Lua, OCaml, Odin,
  Python, Ruby, Rust, Scala, Swift, TypeScript, WGSL, Zig
- **Web**: Astro, CSS, ERB, HEEx, HTML, PHP, SCSS, Svelte, Vue
- **Data and documents**: CUE, diffs, GraphQL, JSON, LaTeX, Markdown, Prisma,
  Protobuf, Rego, SQL, TOML, Typst, XML, YAML
- **Build and infrastructure**: Bash, Bazel, CMake, Dockerfiles, Fish,
  justfiles, Makefiles, Nix, Nushell, Terraform and HCL, tree-sitter queries

See [Languages](docs/languages.md) for file names and embedded languages.

## Usage

```sh
noel                  # start in *scratch*
noel +42 src/main.rs  # open a file at line 42
noel .                # browse a directory in Dired
noel -Q FILE          # ignore your config
noel --health FILE    # check the mode, language server and formatter
```

## Configuration

noel starts with the defaults of `emacs -Q`, so your config only holds what
you would change in an `init.el`. It lives in `~/.config/noel/config.toml`
and uses Emacs's names for settings and commands:

```toml
[settings]
fill-column = 76
indent-tabs-mode = false

[keys.global]
"C-c c" = "compile"

[language.go]
eglot-ensure = true     # start the language server automatically
format-on-save = { command = ["goimports"], quiet = true }
```

[Configuration](docs/configuration.md) covers keymaps, faces, project
settings and moving from Emacs.

## Status

noel is usable as a daily editor on Unix-like systems. The
[roadmap](docs/roadmap.md) lists what is left. These are deliberate
[non-goals](docs/design.md#22-non-goals):

- Emacs Lisp and Emacs packages
- GUI frames, menus and mouse support
- Encodings other than UTF-8, bidirectional text and input methods
- Backup and lock files
- Org, TRAMP, VC, `M-x shell`, `M-x grep` and bookmarks

## Compatibility

GNU Emacs is the specification. The tests type the same keys in noel that
were recorded in a [pinned Emacs build](third_party/emacs-version.txt), and
compare the text, the cursor and the screen. Intentional differences are
listed for [editing](tests/oracle/known-divergences.txt) and for the
[terminal](tests/oracle-tty/known-divergences.txt). No Emacs code is copied
or translated. [Testing Emacs compatibility](docs/testing-coverage.md)
explains how it works.

## Development

```sh
just run FILE    # run the debug build
just check       # formatting, clippy, layering and tests
just             # list all recipes
```

These use [just](https://github.com/casey/just); the tests don't need Emacs.
Start with [AGENTS.md](AGENTS.md) for conventions and the
[design](docs/design.md) for architecture and behavior.
[Performance](docs/performance.md) has the latency budgets and measurements.

## License

MIT; see [LICENSE](LICENSE).
