# Configuring noel

The user config is `$XDG_CONFIG_HOME/noel/config.toml`, by default
`~/.config/noel/config.toml`. Settings and commands have their Emacs names.
The built-in defaults follow
[`emacs -Q`](design.md#23-compatibility-target-emacs--q-with-tree-sitter-modes),
so a config only needs the settings an `init.el` would change.

`noel --check-config` validates the file, and `noel --print-settings` shows
the result. Design [§20](design.md#20-configuration) and
[§27.10](design.md#2710-configuration) have the full specification.

## Example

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

## Keys

`[keys.NAME]` changes a named map (`prog-mode-map`), a mode (`rust-ts-mode`)
or a language (`rust`). A mode's own bindings take priority over the map it
shares with other modes. Set a key to `false` to unbind it.

`C-h k` shows a binding and where it comes from. `--check-config` reports
duplicate keys and prefix conflicts.

## Languages

`[language.NAME]` holds what a mode hook would set in Emacs, such as
`indent-offset`, `eglot-ensure` and `format-on-save`. The names are in the
[language list](languages.md).

A formatter is either a command, as for Go in the example, or the language
server, as for Rust.

## Project config

A `.noel.toml` in a project directory sets buffer settings,
`compile-command`, formatters and language servers for that project. The
first time a setting would run an external command, noel asks whether you
trust the file.

## Highlight queries

To override a language's built-in highlighting without rebuilding, put
queries in `$XDG_CONFIG_HOME/noel/queries/<lang>/`. Reload them with
`M-x noel-reload-queries`.

## Moving from Emacs

In a repository checkout, `just config-diff` compares your `config.toml` with
`~/.emacs.d` and lists the settings that differ. It needs the pinned Emacs at
`/opt/bin/emacs`, which `just install-emacs` builds.
