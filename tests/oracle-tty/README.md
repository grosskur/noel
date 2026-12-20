# Terminal oracle

These cases record what the oracle Emacs (`/opt/bin/emacs`) shows with
`-nw` on a terminal, so noel's redisplay can be compared with it (design
§24.5). Each case types keys into
Emacs running in a pseudo-terminal and records the screen afterwards in
`NAME.expected.txt`. Both files are committed; `cargo test` checks noel
against the recordings without needing Emacs.

```sh
just oracle-tty               # record every case
just oracle-tty 'window-*'    # record the cases whose names match
```

The recipe fails if `/opt/bin/emacs` isn't the commit pinned in
`third_party/emacs-version.txt` (`just install-emacs`), or if any case
fails or times out. It runs the `oracle-tty` binary from `noel-oracle`,
which also takes:

- `--check`: compare with the recorded files instead of writing them. Run it
  after recording to confirm the recordings are reproducible.
- `--print`: print the screens instead of writing them.
- `--keep`: keep each case's temporary directory and print where it is.
- `--raw DIR`: save everything Emacs wrote to the terminal in `DIR/NAME.raw`.
- `--final-quiet-ms N` waits for N milliseconds of quiet after the final
  key. Use `--final-quiet-ms 2650` with `--program` when temporary
  minibuffer messages need time to expire.
- `-j N`: run N cases at a time (default: the number of CPUs, at most 8).
- `--program PATH`: drive `PATH [+LINE:COL FILE]` instead of Emacs, the same
  way, and compare text and cursor position with the recordings.
- `--portable` selects cases that the release binary can open directly
  and checks display attributes as well as text and cursor position.
  Use `just release-pty` for the release binary and `just release-pty-live`
  for both it and the pinned Emacs. The [coverage guide](../../docs/testing-coverage.md)
  explains the exclusions and startup checks.

```sh
cargo run -p noel-oracle --bin oracle-tty -- --check tests/oracle-tty/cases/*.case
```

## Stock startup tests

`just oracle-startup` runs the unmodified oracle Emacs and noel with
`-nw -Q` in fresh pseudo-terminals. It leaves the menu, startup
messages and major mode choice to each editor. It tests both xterm
keys and negotiated Kitty keyboard input. Each editor starts empty,
opens a Python file by extension, receives a multiline bracketed paste,
resizes, prompts on quit and saves the result. A separate interactive
shell checks `C-z`, `fg` and input after resume. The tests keep the
one-row Emacs menu offset visible and compare the save prompts and
file contents. `cargo test -p noel --test startup` runs the noel half
without requiring Emacs.

## Case files

The format is the batch oracle's (see `Case::parse` in
`crates/noel-oracle/src/lib.rs`), with a required `--- size COLSxROWS`
section:

```
# C-x 3 splits side by side, with a | divider column.
--- file long.txt
line 1
<point>line 2
--- keys
C-x 3
--- size 80x24
```

- The first `--- file` is visited with point at `<point>` (or at the start);
  other files only exist on disk. With no file, Emacs stays in an empty
  `*scratch*`.
- `--- set NAME VALUE` lines change settings from `emacs -Q`'s, as in the
  batch oracle; the runner passes them to Emacs in
  `NOEL_ORACLE_SETTINGS`, and they are set before the file is visited.
- Keys are in `kbd` notation. Each key is sent as the bytes an xterm sends
  for it, and the runner waits for Emacs to finish redisplay before sending
  the next. Only keys a terminal can send are allowed: `C-a`..`C-z`,
  `C-@`/`C-SPC`, `C-_`/`C-/`, `M-` as an `ESC` prefix, `RET` `TAB` `LFD`
  `ESC` `SPC` `DEL` `NUL`, and `<up>` `<down>` `<left>` `<right>` `<home>`
  `<end>` `<prior>` `<next>` `<insert>` `<deletechar>` `<f1>`..`<f12>` with
  `S-`, `M-` and `C-` (`S-<right>`, `C-M-<up>`), plus `<backtab>`. Write
  `RET`, not `<return>`. A word that isn't a key, like `fi`, types its
  characters one at a time.
- Use the three standard sizes, and end the case name in the size:
  `window-split-right-80x24`. 80x24 is the classic terminal; 100x30 is a
  larger one whose side-by-side windows are exactly 50 columns, the
  `truncate-partial-width-windows` limit; 200x50 is the only one wider than
  `split-width-threshold` (160), so `display-buffer` splits to the right
  there and below at the other sizes (design §13.2). Run window and
  `display-buffer` cases at all three sizes.

### The environment

Each case runs in a new directory `/tmp/noel-oracle-tty-*/home` that holds
its files and is both the working directory and `$HOME`, so file prompts
show `~/`. noel's side must run cases the same way. `TERM` is
`xterm-256color` and the locale is `C.UTF-8`.

Emacs runs as `emacs -nw -Q -l harness-tty.el`. `harness-tty.el` makes
`emacs -Q`, whose defaults are noel's (design §2.3), deterministic: files
in text mode unless the case names a mode (as `tests/author.el` has it),
no menu bar or startup screen, no backup or lock files, a steady cursor
and a dark background. It visits the file, and tells the runner each time
Emacs is idle. The runner puts
`early-load-path/` first in `EMACSLOADPATH` so that native compilation is
off before Emacs loads any Lisp; see the comments in both files.

## Recordings

`NAME.expected.txt` has one line per screen row, with trailing whitespace
removed and a wide character written once, as `Grid::to_text()` produces;
then `--- cursor COL ROW` (0-based); then, if any cell has non-default
attributes, `--- attrs` with one `ROW START-END ATTRS` line per run of cells
(`fg=N`/`bg=N` xterm palette indexes, `bold`, `dim`, `italic`, `underline`,
`inverse`). `TtyExpected::parse` reads it.

### Masking

Every mode line shows the clock and load average, as in
`(Text) 6:33PM 0.93 -----`. The recordings replace them with `<time>`:
`mask_screen` replaces the span from the clock through the dashes after the
load average with `<time>` when it reaches the end of the row. When the span
ends at a `|` window divider, the replacement is `<time> ---` cut to the
span's length, so the divider and the next window's mode line stay in
place. A narrow window may cut the span anywhere; a prefix of it right
before the window edge is masked the same way. noel's tests must apply
`mask_screen` to their own screen before comparing:

```rust
let want = TtyExpected::parse(&std::fs::read_to_string(path)?)?;
assert_eq!(mask_screen(&grid.to_text()), want.screen);
assert_eq!(grid.cursor, Some(want.cursor));
```

## Adding a case

1. Write `tests/oracle-tty/cases/NAME-COLSxROWS.case`.
2. Run `just oracle-tty 'NAME-*'`.
3. Read `NAME-*.expected.txt` and check that the screen shows what the
   description says.
4. Check that it is reproducible with
   `cargo run -p noel-oracle --bin oracle-tty -- --check tests/oracle-tty/cases/NAME-*.case`,
   and commit both files.

Things the oracle can't record reliably:

- Transient messages such as `[Complete, but not unique]`. They block Emacs
  for `minibuffer-message-timeout` (2 s), and the runner captures the screen
  only once Emacs is idle again, after they are gone.
- Keys that end in the middle of a key sequence (`C-x` alone): after
  `echo-keystrokes` (1 s) Emacs echoes the prefix, so the screen depends on
  timing.
- Characters whose width the terminal and Emacs disagree on: emoji ZWJ
  sequences, flags, variation selectors and the soft hyphen. Emacs writes
  them as it measures them, `vt100` measures them differently, and the
  recorded screen reflects the emulator, not Emacs. The cases use only
  characters both agree on.

## Reviewing differences

The [review procedure](../oracle/README.md#reviewing-deliberate-differences)
covers both batch and terminal recordings. Terminal exceptions fix exact
row, attribute and cursor differences. Run `just oracle-startup` to
exercise both executables directly in pseudo-terminals, including the
usual startup screens and input negotiation outside the harness.
