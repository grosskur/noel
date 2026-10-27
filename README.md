# gmacs

A terminal-only text editor in Rust that behaves like GNU Emacs 30.1 run as
`emacs -nw`: buffers, windows, the kill ring, undo, the minibuffer, keymaps
and prefix arguments, with the same keys and results. It has no Emacs Lisp:
commands are Rust functions and configuration is TOML.

It adds tree-sitter highlighting, indentation and structural motion for Go,
TypeScript, JavaScript, Rust, Python, C, SQL, shell, YAML, JSON, TOML,
Terraform/HCL, Bazel/Starlark, Protobuf, Makefiles, Markdown, Dockerfiles,
justfiles, `go.mod` and diffs, plus format-on-save, `M-x compile` with error
navigation, and shell commands. Grammars and queries are compiled into one
binary.

Status: phases 0 to 6 of the [roadmap](docs/roadmap.md) are implemented.

## Building

You need Rust 1.96 or later and [just](https://github.com/casey/just). The
author builds with clang 21 from `/opt/llvm-21`, set as cargo's linker and C
compiler in `~/.cargo/config.toml`.

```sh
just build            # build everything
just run FILE         # run gmacs
just check            # formatting, clippy and tests: run before committing
just                  # list the other recipes
```

## Usage

```sh
gmacs [+LINE[:COL]] FILE...
```

`-Q` starts without the user config, and `--check-config` validates it and
exits. The user config is `$XDG_CONFIG_HOME/gmacs/config.toml`, and a
project's `.gmacs.toml` sets per-project settings, `compile-command` and
formatters (design §20).

## Documentation

- [docs/design.md](docs/design.md): architecture and behavior.
- [docs/roadmap.md](docs/roadmap.md): phases and the command inventory.
- [AGENTS.md](AGENTS.md): conventions for working on the code.

Emacs 30.1 is the specification: tests record what Emacs does with the same
keys and check that gmacs does the same (design §24). No Emacs code is copied
or translated.

## License

MIT; see [LICENSE](LICENSE).
