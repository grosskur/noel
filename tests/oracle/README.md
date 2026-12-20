# Emacs batch oracle

noel's behavior spec is "do what Emacs does" (design §3). The batch
oracle (design §24.4) makes that testable: each case here is run once in
the oracle Emacs, `/opt/bin/emacs`, built by `just install-emacs` from the
master commit pinned in `third_party/emacs-version.txt`, with the
tree-sitter library noel links. It records what
happened in `NAME.expected.json`, and noel's tests run the same case
headless and compare. `cargo test` never
needs Emacs; only recording does. Per AGENTS.md, every new command needs a
case here, or in the terminal oracle, or a headless test that explains why
neither oracle can cover it.

- `cases/NAME.case`: the case, written by hand.
- `cases/NAME.expected.json`: what Emacs did, recorded by `just oracle`.
- `harness.el`: drives Emacs. Test tooling only; nothing in it is part of
  noel.

## Running

```sh
just oracle              # record every case
just oracle 'kill-*'     # record the cases matching a glob
```

The recipe checks that `/opt/bin/emacs` is the pinned commit, runs the cases in
parallel, and fails if any case fails. To run one case by hand:

```sh
/opt/bin/emacs -Q --batch -l tests/oracle/harness.el CASE.case OUT.json </dev/null
```

Exit status 0 means OUT.json was written. On failure the harness prints a
line starting with `harness:` and writes nothing. Set `NOEL_ORACLE_KEEP=1`
to keep the case's directory under `/tmp`.

## Random cases

```sh
just oracle-fuzz             # 500 random cases, from a new seed
just oracle-fuzz 2000        # more of them
just oracle-fuzz 1 SEED      # one again, from the seed a report names
```

`just oracle-fuzz` (design §24.9) makes cases at random, a short text and
a few editing keys each, records them with the oracle Emacs and runs noel
on them. It shortens each case they differ on to the keys that matter and
writes it, with its recording, to `target/oracle-fuzz/fuzz-SEED.case`.
For each one: find out which of the two is right (the recording is what
Emacs did), fix noel, give the case a name and a description and move it
here with its recording; or, where noel means to differ, list it in
`known-divergences.txt` with the exact field changes described below.

Every random session has an outcome in
`target/oracle-fuzz/results-SEED-PROFILE.tsv`. A missing recording or
a line too wide for the batch comparison counts separately. The fuzzer
confirms disagreements in a fresh Emacs before shortening the sequence,
then confirms the reduction. A reviewed difference requires the same
case input, the same GNU recording and exactly the accepted changes.
The original sequence needs its own case if it differs from its reduction.

## Reviewing deliberate differences

Both oracle suites compare each named exception against a pair of exact
values for every differing field. The terminal suite separates screen
rows, attributes by row, and cursor. Keep the GNU recording intact.
Explain the choice in `known-divergences.txt` alongside the suite's
`cases/` directory. Generate a candidate ledger in a temporary directory
from the workspace root.

```sh
mkdir -p target/review
NOEL_REVIEW_DELTAS="$PWD/target/review" cargo test --no-fail-fast -p noel-core --test oracle --test oracle_tty
```

The review run deliberately fails after writing `oracle-differences.json`
and `oracle_tty-differences.json`. Compare each candidate with its suite's
`known-divergences.json` and update only the reviewed entries. Rerun
`just check` with the environment variable unset. Matching cases must
leave both lists. Missing recordings and orphaned entries fail the test.

## Case files

```
# C-k C-k kills the rest of the line and its newline as one kill
--- file t.txt
fn main() {
<point>    foo(bar);
}
--- file docs/notes.txt
notes<eof>
--- keys
C-k C-k C-y C-y
```

- `#` lines at the top are the description: one sentence saying what the
  case checks. Write it from what Emacs actually does, after looking at
  the recorded result.
- `--- file PATH` creates a file in the case's directory. `PATH` may have
  subdirectories but no `..`. The first file is visited; the others only
  exist on disk. With no file sections the case starts in an empty
  `*scratch*`.
- Each line of a file section ends with a newline. `<eof>` ends the file
  where it appears, so `notes<eof>` has no final newline and `<point><eof>`
  alone is an empty file. A file can't contain a line starting with `--- `.
  Carriage returns and a UTF-8 BOM in the case file are kept as they are.
  Editors tend to strip trailing whitespace, so when a line's trailing
  spaces or tabs matter, follow them with a marker (`<point>`, `<mark>` or
  `<eof>`).
- `<point>` and `<mark>` in the first file set point and an inactive mark,
  and are removed from the text. Without `<point>`, point is at the start.
- `--- mode NAME-mode`: the major mode of the first file. Without it,
  every file is in text mode. Modes Emacs doesn't have are loaded from the
  author's `~/.emacs.d` (`tests/author.el`) when the case is recorded.
- `--- set NAME VALUE`: a setting changed from `emacs -Q`'s, one line
  each, VALUE as Emacs reads it (`t`, `20`, `forward`, `(".")`). Emacs
  sets it as an init file would (`custom-set`, or `set-default`) before
  the files are visited, and noel as the config's `[settings]` would.
  Use it for the author's settings (`use-short-answers t`) and other
  values worth checking; without it, a case checks `emacs -Q`.
- `--- server`: the first file's buffer is managed by a language server,
  the scripted fake one, `noel-fake-lsp` (design §27.12), started for it
  as `M-x eglot` starts one, before the keys. The section's lines are
  the server's script, JSON as `crates/noel-core/src/testing/fake_lsp.rs`
  describes it. The case needs a `--- mode` with a language. In the
  keys, `<wait>` waits until the server has handled everything sent to
  it, so that what it sent back (diagnostics, say) has been handled too,
  and has answered every request, including those eglot defers. Answers
  that jsonrpc holds while it waits, and runs from timers after, as
  eldoc's are, are handled by then too. `<wait>` is a key bound to a
  command, so a question a server's request asks reads the keys after
  it.
  The recording adds `server_text`, the text the server holds for the
  first file, which must be its buffer's.
- `--- keys`: the keys, in Emacs `kbd` notation. Lines are joined with
  spaces, and each space-separated word is parsed by `kbd` on its own:
  `C-x C-f`, `M-<`, `<f3>`, `RET`, `TAB`, `SPC`, `DEL`, `ESC`, and `abc`
  for three plain characters. (Given a whole sequence, `kbd` would drop a
  leading `C-x (` and a trailing `C-x )`; word by word, it doesn't.) Avoid
  words starting with `s-`, `H-` or `A-`, which are modifiers. An empty
  keys section records the starting state.

Name a case `GROUP-WHAT.case`, where the group is one of `motion`,
`insert`, `delete`, `kill`, `yank`, `mark`, `undo`, `case`, `transpose`,
`indent`, `arg`, `macro`, `info`, `minibuf`, `complete`, `file`, `buffer`,
`goto`, `help`, `isearch`, `replace`, `shell`, `lsp`, `fill`, `narrow`,
`register`, `window`, `occur`, `fuzz` or `misc`. Keep each case
small and about one thing.

The Rust parser is `Case::parse` in `crates/noel-oracle`; harness.el has
its own copy. `crates/noel-oracle/tests/cases.rs` parses every case and
every expectation, and checks that the keyless `misc-parse-*` cases record
exactly what the Rust parser read, so drift between the two shows up in
`cargo test`.

## Adding a case

1. Write `cases/NAME.case`.
2. Run `just oracle NAME`.
3. Read `cases/NAME.expected.json` and check that Emacs did what the
   description says. A case that silently records an error or an
   unexpected state is worse than no case. If Emacs surprised you, fix the
   description, not the expectation.
4. Commit both files.

## Recorded fields

`Expected` in `crates/noel-oracle/src/lib.rs` is the schema. Paths inside
the case's directory are written as `<dir>`, everywhere: messages, prompts,
minibuffer contents, buffer text and file contents; the directory's own
name, which eglot calls the project's, is `<dir-name>`. Positions in text that
contains the directory are counted in the text after the substitution.

| Field | Meaning |
|---|---|
| `buffer` | Name of the buffer in the selected window. While the minibuffer is active, the buffer of the window that was selected before it. |
| `text` | That buffer's whole text. |
| `point`, `mark` | 1-based character positions (not bytes), as Emacs counts. `mark` is `null` if the buffer has no mark. |
| `mark_active` | Whether the region is active, after the command loop's own deactivation following the last command. |
| `modified` | `buffer-modified-p`. |
| `kill_ring` | Kill ring entries, newest first, without text properties. |
| `message` | What the echo area shows after the last command, or `null`. Messages that Emacs takes down after a timeout, like `[Sole completion]`, are recorded as shown. While the minibuffer is active, messages appear in brackets after its contents and are recorded that way. Errors appear as Emacs shows them: `End of buffer`, `Buffer is read-only: #<buffer t.txt>`, `After 0 kbd macro iterations: End of buffer`. A `y-or-n-p` answer is echoed as the prompt followed by the key; a `yes-or-no-p` answer isn't. |
| `buffers` | `buffer-list` order (most recently selected first), leaving out internal buffers whose names start with a space. |
| `files` | Every regular file in the case directory afterwards, by relative path. |
| `minibuffer` | If the keys end inside the minibuffer: its `prompt`, `contents`, and `point` (1-based, within the contents). |
| `exited` | Present and true if the keys made Emacs exit (`C-x C-c`); the other fields describe the state just before. |
| `server_text` | Present for a `--- server` case: the text the fake language server holds for the first file, after the keys. |

## The Emacs the cases run in

`emacs -Q`, whose defaults are noel's (design §2.3), made deterministic:
every buffer in `text-mode` unless the case names a mode, no backup or
lock files, no menu bar, no clipboard, `compile-command` as on a machine
with 4 processors, and `transient-mark-mode` on, as in an interactive
`emacs -Q` (batch Emacs starts with it off). The list of known projects
starts empty and is kept in a temporary file, not `~/.emacs.d/projects`,
as noel keeps it only for the session. Everything else is the oracle
Emacs's default: `indent-tabs-mode` on with `tab-width` 8, `fill-column`
70, a final newline added when saving in text mode, questions answered
with `yes`/`no` where Emacs asks with `yes-or-no-p`, `upcase-region` and
`downcase-region` disabled, `electric-indent-mode` (so `RET` indents in
text mode), and `completion-styles` `basic`, `partial-completion` and
`emacs22`. A case changes settings with `--- set` lines.

The case directory is a fresh directory under `/tmp`, and is the default
directory of every buffer. The frame is laid out like an 80x24 terminal: a
22-line window, its mode line, and the echo area.

Both harnesses use `/tmp` rather than the host's `TMPDIR`, since filename
components supply dabbrev expansions, and clear startup messages before
typing the keys. The `shell-command-signal` comparison substitutes the
host's signal description for the Linux name in the recording: Emacs and
noel both use the system's `strsignal`.
The line-count case strips `wc`'s platform-dependent leading padding.

## How the harness works

harness.el sets up the case while it loads, queues the keys in
`unread-command-events`, and lets Emacs finish starting up with the Lisp
variable `noninteractive` cleared. Emacs then enters its ordinary
top-level command loop (recursion depth 0) and runs the keys like typed
input, so undo boundaries, undo amalgamation, `last-command`, kill
appending, prefix arguments, keyboard macros and the minibuffer are all
Emacs's own. After the command that uses the last key, `post-command-hook`
writes the result and Emacs exits.

Batch Emacs is not quite interactive Emacs, and the harness makes up the
difference. Each workaround below was checked by running the cases in a
real `emacs -nw` in a pseudo-terminal and comparing.

- During query-replace, a queued prefix can make `read-key` consume
  the rest of the binding too. The harness keeps those later events
  queued. In terminal Emacs, typing `n C-x f 4 0 RET` at a match sets
  the fill column to 40 and leaves the buffer open.
- The minibuffer: batch `read-from-minibuffer` reads a line from stdin. The
  harness makes the C code use the real minibuffer, for `yes-or-no-p`'s
  first question too. A wrong answer asks again from C, past the harness,
  and the C-level `help-form` isn't seen for queued keys, so those cases
  are terminal-oracle cases (`shell-async-*-80x24`).
- The echo area: batch Emacs has none, so the harness records what an
  interactive Emacs would show, including C-level messages that batch
  Emacs leaves out (`Wrote FILE`, `Keyboard macro defined`), output printed
  to the echo area (`C-h w`), and `current-message`. As interactively, a
  running keyboard macro shows no messages, and each of its commands
  clears the echo area.
- Errors: the harness reports them like the interactive error handler,
  which also ends a keyboard macro being defined.
- Typed-ahead keys: Emacs discards typed-ahead input on errors and some
  prompts, `sit-for` returns early when input is pending, and keys queued
  this way would be read before a running keyboard macro's. The queued keys
  stand for keys typed one at a time, so the harness keeps them through
  all of that, and `sit-for` with no keys left returns as if it timed out.
- The bell: interactively, `ding` while a keyboard macro runs ends the
  macro with an error; the harness does that too.
- `kill-buffer` of a modified file buffer asks only when Emacs is
  interactive; the harness asks where Emacs would.
- Screen lines: `C-n` and `C-p` move by screen lines, which batch Emacs
  can't compute. The harness uses logical lines, with the two fixes that
  make them match screen lines for lines narrower than the window: point
  lands before a tab or wide character that covers the goal column, and
  `C-p` on the first line stays put. `pos-visible-in-window-p` is
  computed from line counts, since there is no redisplay.
- Embedded parsers: in a multi-language mode (`mhtml-ts-mode`) the
  JavaScript and CSS parsers get their ranges from redisplay, when it
  fontifies the text a command changed. The harness brings them up to
  date after each command that changed the text, so that the next one
  sees the trees an interactive Emacs would have.

If the keys run out while Emacs is waiting for input outside the command
loop (an unfinished key sequence, or a prompt read with `read-event` such
as `C-x s`'s questions), an idle timer notices and the case fails instead
of hanging. Cases also fail if the keys end with a prefix argument pending,
if Emacs exits with keys left, or if Emacs tried to read from stdin.

## What the batch oracle can and can't test

Batch cases cover editing, killing and yanking, the mark, undo, keyboard
macros, prefix arguments, the minibuffer and completion, files, buffers,
and the messages these commands show. They can't cover:

- Windows and display: splitting, `C-x o`, scrolling (`C-v`, `M-v`, `C-l`,
  `M-r`), the mode line, `*Completions*` placement, and lines wider than the
  window. These go to the terminal oracle in `tests/oracle-tty/`. A batch
  case may open a window (`C-x 4 f`, `C-h k`, `C-x C-b`), but only the
  selected window's buffer and the buffer list are recorded.
- Anything that depends on time: idle timers (`show-paren-mode`, eldoc,
  `M-x`'s key-binding hints), messages that disappear after a delay
  (recorded as shown), auto-save.
- `C-g` typed while a command is running, which interrupts it: queued
  keys arrive between commands, so `C-g` only acts through its key
  bindings (`keyboard-quit`, `abort-minibuffers`).
- `C-z` and `C-x C-z` (suspending), the clipboard and bracketed paste,
  and files changed outside Emacs.
- What asynchronous processes (`M-&`, `M-x compile`) print and how they
  end: Emacs only reads their output while it waits for input, which it
  doesn't before the result is written. Synchronous ones (`M-!`, `M-|`)
  work, and the `shell` cases use deterministic commands (`echo`,
  `printf`, `seq`, `tr`). An asynchronous command that keeps running
  (`sleep 10`) shows its buffer and questions reliably.
- Language-aware commands, which are tested against formatter output
  (design §24.6), since `emacs -Q` doesn't have the author's language
  modes.
- Contents of help and list buffers (`*Help*`, `*Buffer List*`,
  `*Completions*`), which describe Emacs rather than noel.
- Tracked files in a Git repository. A case's files can make a repository
  (`.git/HEAD` holding `ref: refs/heads/main`, and empty
  `.git/objects/.keep` and `.git/refs/.keep`), but every file in it is
  untracked, since an index is binary.

Keep lines under 80 columns and buffers under 22 lines, so screen lines
equal logical lines and nothing scrolls. Answer every prompt within the
keys. `M-x` completion depends on which commands exist, so choose inputs
whose matches are commands noel has too (`ren-buf`, not `fi-fi`, which in
Emacs also matches `find-alternate-file` and many others).
