# noel

A terminal-only text editor in Rust that behaves like GNU Emacs run as
`emacs -nw`: buffers, windows, the kill ring, undo, the minibuffer, keymaps
and prefix arguments, with the same keys and results.

The name stands for "NO Emacs Lisp". noel has the look and feel of Emacs
without what most people would call its defining feature: commands are Rust
functions and configuration is TOML.

It adds tree-sitter highlighting, indentation and structural motion for Go,
TypeScript, JavaScript, Rust, Python, C, Java, Zig, SQL, shell, YAML, JSON,
TOML, Terraform/HCL, Bazel/Starlark, Protobuf and its text format, Makefiles,
CMake, Markdown, Dockerfiles, justfiles, `go.mod`, `go.work`, diffs and tree-sitter's
own queries, plus format-on-save, `M-x compile` with error navigation, and shell
commands. Grammars and queries are compiled into one binary. It talks to
language servers as Emacs's eglot does: `M-x eglot` or `eglot-ensure = true`
in a language's config, then `M-.` and `M-?`, flymake's diagnostics,
documentation in the echo area, `C-M-i`, `refactor-rename` and
`eglot-format-buffer` (design §27).

Status: phases 0 to 6 of the [roadmap](docs/roadmap.md) are implemented,
along with the LSP client (push and pull diagnostics,
`eglot-list-connections`, `xref-query-replace-in-results`), scroll-region
rendering, per-window highlight caching, and differential fuzzing from
phase 7.

## Building

You need Rust 1.96 or later and [just](https://github.com/casey/just). The
author builds with clang 21 from `/opt/llvm-21`, set as cargo's linker and C
compiler in `~/.cargo/config.toml`.

```sh
just build            # build everything
just run FILE         # run noel
just check            # formatting, clippy and tests: run before committing
just                  # list the other recipes
```

## Usage

```sh
noel [+LINE[:COL]] FILE...
```

`-Q` starts without the user config, and `--check-config` validates it and
exits. The user config is `$XDG_CONFIG_HOME/noel/config.toml`, and a
project's `.noel.toml` sets per-project settings, `compile-command`,
formatters and language servers (design §20, §27.10).

## Documentation

- [docs/design.md](docs/design.md): architecture and behavior.
- [docs/roadmap.md](docs/roadmap.md): phases and the command inventory.
- [AGENTS.md](AGENTS.md): conventions for working on the code.

Emacs is the specification, at a pinned commit of its master branch
(`third_party/emacs-version.txt`): tests record what Emacs does with the
same keys and check that noel does the same (design §24). No Emacs code is
copied or translated.

## License

MIT; see [LICENSE](LICENSE).
