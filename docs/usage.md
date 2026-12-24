# Using noel

The keys and commands are Emacs's. This guide covers the command line and
points out the main features. The [command inventory](commands.md) lists
every command and global binding, and `C-h` gives help inside the editor.

## Command line

```sh
noel [-nw] [-q|-Q] [+LINE[:COL]] [FILE...]
noel --check-config
noel [-q|-Q] --print-settings
noel [-q|-Q] --health [FILE]
noel --version
```

With no files, noel opens `*scratch*`. A directory opens in Dired.

| Option | Effect |
|---|---|
| `+LINE[:COL]` | Open the next file at that line and, optionally, column. |
| `-q`, `-Q` | Start without the user config. |
| `-nw` | Does nothing. It lets noel replace `emacs -nw` in aliases and `$EDITOR`. |
| `--check-config` | Validate the user config and exit. |
| `--print-settings` | Print the effective settings. Add `-Q` for the built-in defaults. |
| `--health [FILE]` | Report how noel would handle a file (see below). |
| `--version` | Print the version and exit. |

`--health FILE` reports the file's mode, grammar, highlight query overrides,
configuration and trust, and the paths of its language server and formatter.
Without a file, it checks all languages in the current directory. It runs no
project commands. Missing optional tools are only informational, but config
or query problems give a nonzero exit status.

## Editing

noel has the kill ring, transient mark and shift selection, narrowing,
registers, rectangles, prefix arguments, keyboard macros, split windows and
minibuffer completion. Undo is linear, as in Emacs, and includes `undo-redo`
and `undo-in-region`.

## Search and replace

Regexps use Emacs syntax, including the backreferences `\1` to `\9`.

| Keys or command | Effect |
|---|---|
| `C-s`, `C-r` | Search forward or backward as you type. |
| `M-%`, `C-M-%` | Query replace a string or a regexp. |
| `M-s o` | List the matching lines in a buffer. |
| `C-x p g` | Search the project for a regexp. |
| `flush-lines`, `keep-lines`, `how-many` | Delete, keep or count matching lines. |

## Dired

Open a local directory with `noel .` or `C-x d`, or jump to the current file
in its directory with `C-x C-j`.

| Keys | Effect |
|---|---|
| `m` | Mark a file. |
| `C`, `R` | Copy or rename the marked files. |
| `A`, `Q` | Search the marked files, or query replace in them. |
| `d`, `x` | Flag a file for deletion, then delete the flagged files. |

The design lists [all the keys and the limits](design.md#176-dired).

## Code

Tree-sitter modes provide highlighting, indentation, comments, paren
matching, filling (`M-q`), `imenu` (`M-g i`) and motion over expressions,
lists and functions. [Languages](languages.md) lists the modes.

### Language servers

Start a server with `M-x eglot`, or automatically by setting `eglot-ensure`
for a [language](configuration.md#languages).

| Keys or command | Effect |
|---|---|
| `M-.`, `M-?` | Go to a definition, or find references. |
| `C-M-i` | Complete at point. |
| `refactor`, `refactor-rename` | Choose a code action, or rename a symbol. |
| `eglot-format-buffer` | Format the buffer. |

Diagnostics appear through `flymake` and documentation in the echo area
through `eldoc`. Semantic tokens and inlay hints are supported too.

### Building and formatting

- `M-x compile` runs a build, and `next-error` visits each error.
- Format-on-save uses an external formatter or the language server, and
  applies the result as a minimal diff.
- `C-x p` is the prefix for project commands.
- `diff-buffer-with-file` shows your unsaved changes.
- `M-!`, `M-|` and `M-&` run shell commands. Asynchronous commands write to
  a PTY when one is available. To use pipes, set
  `process-connection-type = false` under `[settings]`.

## Markdown

Markdown has a read-only view mode, outline navigation, and table conversion
from and export to CSV and TSV. `M-.` works inside a fenced code block when a
language server for its language is running.

## Terminal

noel supports truecolor and 256 colors, the kitty keyboard protocol and
bracketed paste. It detects a light or dark background with OSC 11 and syncs
the clipboard with OSC 52. Scroll regions keep redraws small.

## Recovering work

noel auto-saves periodically, and makes emergency saves on signals and
panics. After a crash, visit the file and run `M-x recover-this-file`.
