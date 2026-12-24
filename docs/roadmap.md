# noel roadmap

Status: draft. Last updated 2026-12-20. Companion document: [design.md](design.md).

## How to read this

The phases are ordered so noel becomes usable as early as possible, and each
phase builds on the design without throwaway work. There are three
milestones:

- **M1, plain-text daily use** (end of phase 3): noel edits notes, config
  files and commit messages, and works as `$EDITOR`.
- **M2, code-aware** (end of phase 5): highlighting, indentation and
  structural commands for the tier-1 languages.
- **M3, replaces `emacs -nw`** (end of phase 6): format-on-save, compile and
  error navigation, shell commands.

Each phase lists its goal, work items, the commands it adds (with their Emacs
key bindings), tests, and exit criteria. Together, the command lists are the
**command inventory** that design §2.1 refers to. For the current
registry, global bindings and Emacs comparison see [commands.md](commands.md).
Regenerate it with `just command-inventory` after changing the registry
or keymaps.

Size estimates are rough counts of non-test Rust lines, to compare phases
with each other. They are not schedule promises.

**Rule for every phase**: each new command gets an Emacs oracle case
(design §24.4) or a headless test with a written reason why the oracle can't
cover it. A phase isn't done until its oracle cases pass.

## Overview

| Phase | Theme | Milestone | Size |
|---|---|---|---|
| 0 | Bootstrap: an end-to-end slice and test infrastructure | | ~1.5k |
| 1 | Text core: rope, markers, undo, file decoding | | ~2.5k |
| 2 | Command loop and editing commands | | ~3.5k |
| 3 | Minibuffer, files, buffers, windows, display | **M1** | ~5k |
| 4 | Search and replace | | ~2.5k |
| 5 | Tree-sitter: highlighting, indentation, structure | **M2** | ~3.5k |
| 6 | Development workflow | **M3** | ~2.5k |
| 7 | Beyond parity (backlog) | | open-ended |

Phases 4, 5 and 6 all depend on phase 3, but not on each other. If
format-on-save matters sooner, phase 6's formatter work can move ahead of
phase 5.

---

## Phase 0: Bootstrap

**Goal**: a thin slice through every layer, on the final architecture. Open a
file, see it, move around, type, save, quit. Have the test infrastructure
ready so every later phase starts with tests.

### Work

- **Repository**
  - [x] Build with clang 21 from `/opt/llvm-21`, set in
        `~/.cargo/config.toml` (design §25).
  - [x] `.gitignore` for `target/` and `third_party/emacs/`.
        `third_party/emacs-version.txt` stays tracked.
  - [x] `git init`.
  - [x] `justfile` with the development recipes (design §25), including
        `just fetch-emacs`, which downloads the commit named in
        `third_party/emacs-version.txt` into `third_party/emacs/`.
  - [x] Top-level `AGENTS.md`, with the contents listed in design §25.
- **Workspace**
  - [x] Cargo workspace with `noel-text`, `noel-syntax` (empty for now),
        `noel-core`, `noel-tty` and `noel`.
  - [x] Make the `justfile` recipes pass: `just check` runs fmt, clippy,
        the layering check and the tests.
  - [x] Pin ropey to the `2.x` branch.
- **`noel-tty`**
  - [x] Raw mode, alternate screen, and a panic hook that restores the
        terminal.
  - [x] Input thread turning termina events into `Event::Key`/`Resize`.
  - [x] Grid diff writer (repaint changed rows; scroll regions come later).
- **`noel-core`**
  - [x] `Key` type, plus a `kbd`-syntax parser and printer.
  - [x] Single buffer and window.
  - [x] Minimal global keymap with prefix-key support (`C-x`).
- **Redisplay v0**
  - [x] Text rows, tabs, `\` continuation, cursor.
  - [x] Mode line skeleton (`-UU-:**-  name  (LINE,COL)`).
  - [x] Echo area.
- **Files**
  - [x] Open the file named on the command line; save it in place.
- **Tests**
  - [x] Headless `Harness` (keys → state assertions).
  - [x] `Grid` rendered as text for `insta` snapshots.
  - [x] `tests/oracle/harness.el` (the command-loop driver, design §24.4).
  - [x] Case-file parser.
  - [x] `just oracle` recipe writing `*.expected.json`.
  - [x] A test that runs noel headless on each case and compares the
        results.

### Commands

| Group | Bindings |
|---|---|
| Motion | `C-f` `forward-char`, `C-b` `backward-char`, `C-n` `next-line`, `C-p` `previous-line`, `C-a` `move-beginning-of-line`, `C-e` `move-end-of-line`, arrow keys |
| Editing | printable keys `self-insert-command`, `RET` `newline`, `DEL` `delete-backward-char`, `C-d` `delete-char` |
| Files and exit | `C-x C-s` `save-buffer` (no prompts yet), `C-x C-c` `save-buffers-kill-terminal` (exits after one y/n if modified) |

### Exit criteria

- A real file can be edited and saved in a real terminal.
- A deliberate panic (a debug-only command) leaves the terminal usable.
- At least three oracle cases pass.
- `just check` is green.

---

## Phase 1: Text core

**Goal**: a correct, heavily tested text model (design §8) that the rest of
noel can rely on.

### Work

- [x] `Text` on ropey 2 (`metric_lines_lf`, `metric_chars`), with
      `replace()` as the only mutation: validate first, then points, undo,
      rope, markers, change log, tick (design §8.2).
- [x] Position helpers: line/column, tree-sitter `Point`, character index
      (for `C-x =` and the oracle's 1-based positions), grapheme boundaries.
- [x] Markers with `StayBefore`/`Advance` insertion types, and leak detection
      in debug builds.
- [x] Undo engine (design §8.4): entries, boundaries, an amalgamation hook,
      `primitive-undo`, an undo-sequence cursor, the undo-redo equivalence
      table, and size limits. The commands themselves arrive in phase 2.
- [x] File decoding and encoding: UTF-8 validation (invalid opens read-only),
      BOM, CRLF detection and round trip, mixed line endings kept as they
      are.
- [x] The rope chunk cursor adapter for `regex-cursor`, with a smoke test.
- [x] Benchmarks: edits in a 10 MB rope, adjusting 100 markers, a
      `byte_to_line` sweep.

### Tests

- Property tests: random edit scripts agree with a `String` model; markers
  stay ordered and in bounds; undoing everything restores the text and the
  unmodified state; undo, redo and undo again round-trips.
- Round-trip tests for files: LF, CRLF, BOM, empty, no final newline, a
  single 50 MB line.

### Exit criteria

- Property suites pass at 10 000 cases each.
- A typical single-character edit in a 10 MB buffer takes under 10 µs,
  including marker updates and undo recording.

---

## Phase 2: Command loop and editing commands

**Goal**: editing in one buffer and one window feels like Emacs.

### Work

- [x] Command registry with names, doc strings and `CmdFlags`; the
      `register_commands!` macro (design §11.1).
- [x] Keymaps with prefixes, `ESC` as a Meta prefix, prefix echo after
      `echo-keystrokes`, and messages like "C-x C-z is undefined" (design
      §10.3).
- [x] Terminal key normalization and kitty-protocol negotiation (design
      §10.2).
- [x] Prefix arguments (design §11.2), `last-command`/`this-command` (§11.3),
      the full command-loop iteration (§11.4), and redisplay skipped while
      input is pending.
- [x] Quit flag, `keyboard-quit`, and `CmdError` display with the bell
      (design §11.6–11.7).
- [x] Kill ring with append and prepend rules, `yank`, and `yank-pop`
      rotation (design §9.4).
- [x] OSC 52 on kill, and bracketed paste handled as `xterm-paste` (pushed
      onto the kill ring, then yanked).
- [x] Mark and region with Transient Mark mode, mark ring, and shift
      selection (design §9.5).
- [x] Undo amalgamation (20 commands) wired into `self-insert-command` and
      the delete commands.
- [x] `C-n`/`C-p` move by screen line with a goal column, using the
      window's row layout.
- [x] Keyboard macros (design §11.8).
- [x] Suspend and resume (`C-z`): restore the terminal, `SIGTSTP`, then on
      `SIGCONT` re-initialize and repaint.

### Commands

| Group | Bindings |
|---|---|
| Motion | `M-f` `forward-word`, `M-b` `backward-word`, `M-m` `back-to-indentation`, `C-x C-n` `set-goal-column`, `M-{` `backward-paragraph`, `M-}` `forward-paragraph`, `M-a` `backward-sentence`, `M-e` `forward-sentence`, `M-<` `beginning-of-buffer`, `M->` `end-of-buffer`, `<home>`, `<end>` |
| Inserting | `C-j` `electric-newline-and-maybe-indent` (plain newline until phase 5), `C-o` `open-line`, `C-M-o` `split-line`, `C-q` `quoted-insert`, `<insert>` `overwrite-mode`, `M-i` `tab-to-tab-stop`, `M-/` `dabbrev-expand` |
| Deleting | `<deletechar>` `delete-forward-char`, `M-\` `delete-horizontal-space`, `M-SPC` `cycle-spacing`, `C-x C-o` `delete-blank-lines`, `M-^` `delete-indentation`, `C-x TAB` `indent-rigidly`, `M-x delete-trailing-whitespace`, `M-x untabify`, `M-x tabify`, `M-x align-regexp` |
| Killing and yanking | `C-k` `kill-line`, `M-d` `kill-word`, `M-DEL` `backward-kill-word`, `M-k` `kill-sentence`, `C-x DEL` `backward-kill-sentence`, `C-w` `kill-region`, `M-w` `kill-ring-save`, `C-M-w` `append-next-kill`, `M-z` `zap-to-char`, `C-y` `yank`, `M-y` `yank-pop` (after a yank) |
| Mark | `C-SPC`/`C-@` `set-mark-command` (`C-u C-SPC` pops), `C-x C-SPC` / `C-x C-@` `pop-global-mark`, `C-x C-x` `exchange-point-and-mark`, `C-x h` `mark-whole-buffer`, `M-@` `mark-word`, `M-h` `mark-paragraph`, shifted motion keys |
| Narrowing | `C-x n n` `narrow-to-region`, `C-x n p` `narrow-to-page`, `C-x n d` `narrow-to-defun`, `C-x n w` `widen` |
| Registers | `C-x r SPC` / `C-x r C-SPC` `point-to-register`, `C-x r j` `jump-to-register`, `C-x r s` / `C-x r x` `copy-to-register`, `C-x r i` / `C-x r g` `insert-register`, `C-x r n` `number-to-register`, `C-x r +` `increment-register`, `C-x r B` `buffer-to-register`, `C-x r F` `file-to-register`, `C-x r w` `window-configuration-to-register`, `C-x r f` `frameset-to-register`, `M-x append-to-register`, `M-x prepend-to-register`, `M-x list-registers`, `M-x view-register` |
| Rectangles | `C-x SPC` `rectangle-mark-mode`, `C-x r r` `copy-rectangle-to-register`, `C-x r k` `kill-rectangle`, `C-x r M-w` `copy-rectangle-as-kill`, `C-x r d` `delete-rectangle`, `C-x r y` `yank-rectangle`, `C-x r c` `clear-rectangle`, `C-x r o` `open-rectangle`, `C-x r t` `string-rectangle`, `C-x r N` `rectangle-number-lines`, `M-x string-insert-rectangle`, `M-x delete-whitespace-rectangle`. In rectangle mark mode `C-t` replaces and `C-o` opens. |
| Undo | `C-/`, `C-_`, `C-x u` `undo`, `M-x undo-only`, `C-?`, `C-M-_` `undo-redo` |
| Case and transposing | `M-u` `upcase-word`, `M-l` `downcase-word`, `M-c` `capitalize-word`, `C-x C-u` `upcase-region`, `C-x C-l` `downcase-region`, `C-t` `transpose-chars`, `M-t` `transpose-words`, `C-x C-t` `transpose-lines` |
| Arguments and control | `C-u` `universal-argument`, `M-0`…`M-9` and `C-0`…`C-9` `digit-argument`, `M--` and `C--` `negative-argument`, `C-g` `keyboard-quit`, `ESC ESC ESC` `keyboard-escape-quit`, `C-x z` `repeat`, `C-M-c` `exit-recursive-edit`, `C-z` and `C-x C-z` `suspend-frame` |
| Information | `C-x =` `what-cursor-position`, `M-=` `count-words-region` |
| Keyboard macros | `C-x (` `kmacro-start-macro`, `<f3>` `kmacro-start-macro-or-insert-counter`, `C-x )` `kmacro-end-macro`, `<f4>` `kmacro-end-or-call-macro`, `C-x e` `kmacro-end-and-call-macro`, `C-x C-k r` `apply-macro-to-region-lines`, `C-x C-k C-c` `kmacro-set-counter`, `C-x C-k C-i` `kmacro-insert-counter`, `C-x C-k n` `kmacro-name-last-macro`, `C-x q` `kbd-macro-query` |

### Tests

At least one oracle case per command, plus cases for interactions:

- kill appending across `C-k`, `M-d` and `C-w`, and prepending with `M-DEL`;
- `C-M-w`;
- undo chains broken by `C-g` and by motion;
- the 20-command amalgamation limit;
- `yank-pop` rotation and its wrap-around, and a later `C-y` yanking at the
  moved yank pointer;
- every command with `C-u`, `C-u 3`, `M--` and `0` arguments where meaningful;
- shift selection;
- macros containing errors.

### Exit criteria

- All phase-2 oracle cases pass.
- Editing one file in a real session, by muscle memory, produces no
  surprises. Every surprise found becomes a new oracle case.

---

## Phase 3: Minibuffer, files, buffers, windows, display (M1)

**Goal**: everything needed to use noel every day for plain text.

### Work

- **Minibuffer** (design §12)
  - [x] Nested command loops (design §11.5) and the read functions.
  - [x] Completion with `basic` and `partial-completion`, the bracketed
        status messages, and the `*Completions*` window.
  - [x] File-name reading: shadowing, `~`, `$VAR`, ignored extensions.
  - [x] Defaults and future history; per-kind history.
  - [x] `y-or-n-p`; messages shown while the minibuffer is active.
- **Commands and help**
  - [x] `M-x` with built-in aliases (`help`) and configured ones
        (for example, `qrr` in the sample config).
  - [x] Help commands generated from the registry.
- **Buffers**
  - [x] Several buffers, MRU order, uniquify naming.
  - [x] Special buffers: `*scratch*`, `*Messages*`, `*Buffer List*`,
        `*Help*`, `*Warnings*`.
- **Files** (design §17)
  - [x] Open, save, write, save-some, alternate, insert.
  - [x] Read-only files and new files.
  - [x] Large-file prompt.
  - [x] Detecting files changed outside noel; `revert-buffer`.
  - [x] `+LINE:COL` and multiple files on the command line.
  - [x] Full exit flow: `save-some-buffers` questions, then the
        running-process question (phase 6).
- **Windows** (design §13.1–13.2)
  - [x] Window tree, splitting and resizing, dividers.
  - [x] Per-window point.
  - [x] `display-buffer` policy.
- **Display** (design §13.3–13.8)
  - [x] All glyph rules.
  - [x] Face table, color-depth detection, background detection (OSC 11),
        color approximation.
  - [x] Region highlighting.
  - [x] Complete mode line, including the time and load average.
  - [x] Scrolling as `scroll-conservatively` defines it.
  - [x] Truncation for narrow windows.
  - [x] Long lines.
  - [x] Synchronized output.
- **Settings and config** (design §9.3, §20)
  - [x] Typed settings registry.
  - [x] Loading the TOML config, `*Warnings*`, `--check-config`, `-q`/`-Q`.
  - [x] `M-x set-variable`, `C-h v`.
- **Safety** (design §17.5, §22)
  - [x] Auto-save to the state directory; `recover-this-file`.
  - [x] Emergency auto-save on `SIGHUP`/`SIGTERM` and on panics.
  - [x] `catch_unwind` around commands and redisplay; crash log.
- **Terminal oracle** (design §24.5)
  - [x] Pseudo-terminal runner, `vt100` screen capture, masking, and cases at
        80×24, 100×30 and 200×50, run by a `just oracle-tty` recipe.

### Commands

| Group | Bindings |
|---|---|
| Files | `C-x C-f` `find-file`, `C-x C-r` `find-file-read-only`, `C-x C-v` `find-alternate-file`, `C-x 4 f` `find-file-other-window`, `C-x 4 r` `find-file-read-only-other-window`, `M-x make-directory`, `C-x C-s` `save-buffer`, `C-x C-w` `write-file`, `C-x s` `save-some-buffers`, `C-x i` `insert-file`, `C-x C-q` `read-only-mode`, `M-x revert-buffer`, `C-x x g` `revert-buffer-quick`, `M-x recover-this-file`, `M-x diff-buffer-with-file` (in a diff: `RET`/`o`/`C-c C-c` `diff-goto-source`, `C-c C-f` `next-error-follow-minor-mode`), `M-x global-auto-revert-mode` |
| Search results | `M-s o` `occur`, `C-x p g` `project-find-regexp`. Both support `next-error`. |
| Projects | `C-x p d` `project-find-dir`, `M-x project-dired`, `C-x p f` `project-find-file`, `C-x p c` `project-compile`, `C-x p !` `project-shell-command`, `C-x p &` `project-async-shell-command`, `C-x p b` `project-switch-to-buffer`, `C-x p k` `project-kill-buffers`, `C-x p x` `project-execute-extended-command`, `C-x p r` `project-query-replace-regexp` (and `M-x fileloop-continue`), `C-x p p` `project-switch-project`, `C-x p o` `project-any-command` |
| Buffers | `C-x b` `switch-to-buffer`, `C-x 4 b` `switch-to-buffer-other-window`, `C-x k` `kill-buffer`, `C-x C-b` `list-buffers`, `C-x <left>` `previous-buffer`, `C-x <right>` `next-buffer`, `M-x rename-buffer` (`C-x x r`), `C-x x u` `rename-uniquely`, `C-x x i` `insert-buffer`, `C-x x t` `toggle-truncate-lines` |
| Windows | `C-x 2` `split-window-below`, `C-x 3` `split-window-right`, `C-x o` `other-window`, `C-x 0` `delete-window`, `C-x 1` `delete-other-windows`, `C-x ^` `enlarge-window`, `C-x }` `enlarge-window-horizontally`, `C-x {` `shrink-window-horizontally`, `C-x -` `shrink-window-if-larger-than-buffer`, `C-x +` `balance-windows`, `C-x 4 0` `kill-buffer-and-window`, `C-M-v` `scroll-other-window`, `C-M-S-v` `scroll-other-window-down`, `M-<home>` `beginning-of-buffer-other-window`, `M-<end>` `end-of-buffer-other-window` |
| Scrolling | `C-v`/`<next>` `scroll-up-command`, `M-v`/`<prior>` `scroll-down-command`, `C-l` `recenter-top-bottom`, `C-M-l` `reposition-window`, `M-r` `move-to-window-line-top-bottom`, `M-x toggle-truncate-lines` |
| Minibuffer | `TAB` `minibuffer-complete`, `SPC` `minibuffer-complete-word`, `?` `minibuffer-completion-help`, `RET` `minibuffer-complete-and-exit`/`exit-minibuffer`, `M-p`/`M-n` history, `C-g` `abort-minibuffers` |
| Completions | `M-<up>`/`M-<down>` move through completions, `M-RET` `minibuffer-choose-completion`, `M-v` `switch-to-completions`, `RET` `choose-completion`, `C-g` `delete-completion-window` |
| Going places | `M-x` `execute-extended-command`, `M-g g`/`M-g M-g` `goto-line`, `M-g c` `goto-char`, `M-g TAB` `move-to-column`, `M-g i` `imenu` |
| Help | `C-h C-h`/`C-h ?` `help-for-help` (alias `M-x help`), `C-h k` `describe-key`, `C-h c` `describe-key-briefly`, `C-h f` `describe-function`, `C-h v` `describe-variable`, `C-h b` `describe-bindings`, `C-h w` `where-is`, `C-h a` `apropos-command`, `C-h m` `describe-mode`, `C-h e` `view-echo-area-messages`, `C-h l` `view-lossage`, `C-h x` `describe-command`, `C-h o` `describe-symbol`, `C-u C-x =` `describe-char`, `M-x version` (`emacs-version`); `g` in `*Help*` and `*Apropos*` makes them again |
| Kill ring | `M-y` without a preceding yank: pick from the kill ring with completion |

### Tests

- Oracle (batch): minibuffer editing and completion sequences, buffer
  switching defaults, `kill-buffer` prompts, `save-some-buffers` answers.
- Oracle (terminal): `C-v`/`M-v` at the buffer edges, `C-l` cycling, the
  recentering after `M->`, the minimal scrolling that `scroll-conservatively`
  gives after isearch-like jumps, continuation and truncation glyphs,
  mode-line contents, `C-x 2`/`C-x 3` layout, `*Completions*` placement,
  behavior at each terminal size.
- Headless: config errors, auto-save timing, external-modification prompts,
  crash recovery (panic, then check the auto-save file).

### Exit criteria (M1)

- noel is the author's `$EDITOR` and plain-text editor for a week with no
  data loss.
- All batch and terminal oracle cases pass.
- The keystroke latency budgets in design §23 are met for plain text.

---

## Phase 4: Search and replace

**Goal**: isearch and query-replace that are indistinguishable from Emacs's.

### Work

- [x] Translation from Emacs regex syntax (design §8.6), with errors that
      name the unsupported construct.
- [x] Search engine: forward and backward, literal and regex, case-folding
      rules (`search-upper-case 'not-yanks`), and bounded searches.
- [x] isearch as a nested loop with its state stack: wrapping, failure
      handling, exit rules, lazy highlighting, and the saved mark (design
      §16).
- [x] `query-replace` and the regex version: prompts and history, every
      answer key, case preservation, region limits, `\&` and `\N` in
      replacements, Emacs-identical undo grouping.
- [x] Line commands that use search: `how-many`, `flush-lines`, `keep-lines`.

### Commands

| Group | Bindings |
|---|---|
| isearch | `C-s` `isearch-forward`, `C-r` `isearch-backward`, `C-M-s` `isearch-forward-regexp`, `C-M-r` `isearch-backward-regexp`, `M-s .` `isearch-forward-symbol-at-point`, `M-s w` `isearch-forward-word`, `M-s _` `isearch-forward-symbol`, `M-s h r` `highlight-regexp`, `M-s h .` `highlight-symbol-at-point`, `M-s h u` `unhighlight-regexp` (and `C-x w h`, `C-x w .`, `C-x w r` in `hi-lock-mode`). Inside isearch: `M-s w`, `M-s _`, `C-s`, `C-r`, `DEL`, `C-w`, `M-y`, `M-e`, `M-c`, `M-r`, `RET`, `C-g`, `M-%`, `C-M-%` |
| Replace | `M-%` `query-replace`, `C-M-%` `query-replace-regexp`, `M-x replace-string`, `M-x replace-regexp` |
| Lines | `M-x how-many` (`count-matches`), `M-x flush-lines`, `M-x keep-lines`, `M-x sort-lines`, `M-x reverse-region`, `M-x delete-duplicate-lines`, `M-x sort-fields`, `M-x sort-numeric-fields`, `M-x duplicate-line` |

### Tests

- A regex corpus compared against `re-search-forward` in batch Emacs:
  common patterns from the author's history, plus generated patterns.
  (Done with common patterns written for the corpus, as there is no
  saved search history to draw on, and 400 generated ones; see
  `tests/regex/`.)
- Oracle cases for isearch key sequences: fail then wrap, `C-w` growth,
  `DEL` through failures, exit by a command key, `C-g` in both states.
- Oracle cases for query-replace sessions with each answer, followed by undo.

### Exit criteria

- The corpus agrees with Emacs on every supported pattern.
- isearch and query-replace oracle cases pass.
- Searching a 10 MB file takes under 50 ms.

---

## Phase 5: Tree-sitter (M2)

**Goal**: code-aware editing for the tier-1 languages, then tier 2 (design
§15.1).

**No Emacs code is copied** (design §4, D12). Rule tables and queries are
written for noel and checked against behavior.

### Work

- [x] `noel-syntax`:
  - grammar registry (tier 1, then tier 2);
  - language detection by mode cookie, then shebang, then file-name
    patterns, as `set-auto-mode` orders them;
  - a `just sync-queries` recipe to vendor the crates' queries into
    `runtime/queries/`;
  - the TypeScript query concatenation (TS+JS, plus JSX for TSX);
  - proto's unexported queries; HCL highlights, written or taken from
    Helix;
  - a query override directory and `noel-reload-queries`.
- [x] Incremental parsing with time budgets, and background reparsing for
      large files (design §15.3).
- [x] Persistent embedded syntax trees, reuse of highlighting across
      edits and scrolling, and a shared parser pool that prioritizes
      visible buffers. Measure mixed-language editing with `just bench-trees`.
- [x] Highlighting, with the capture-to-face table and longest-prefix
      fallback (design §15.4).
  - Tune each tier-1 language's queries so it looks like the author's
    current Emacs, compared side by side.
- [x] `show-paren-mode` and `blink-matching-paren`.
- [x] Comments: syntax per language, `comment-dwim`, `comment-line`,
      `comment-region`, `uncomment-region`, `default-indent-new-line`.
- [x] Word and symbol characters per language; sexp, list and defun
      motion (design §15.6).
- [x] Indentation engine (design §15.5):
  - the rule DSL, and rule tables for Go, Rust,
    TypeScript/TSX/JavaScript, JSON and C, written from each grammar's
    node types;
  - generic nesting;
  - cycling for Python and relative indentation for YAML and Bazel;
  - Makefile recipe tabs;
  - electric indentation on `RET` and on electric characters.
- [x] Filling: `M-q` that understands comments and strings, and
      reindents a defun in code; `set-fill-column`.
- [x] `M-x noel-inspect-syntax`: show the node path at point, for tuning
      queries and rules.

### Commands

| Group | Bindings |
|---|---|
| Indentation | `TAB` `indent-for-tab-command`, `RET` `newline` (electric indent), `C-j` `electric-newline-and-maybe-indent`, `C-M-\` `indent-region`, `DEL` `python-indent-dedent-line-backspace` in Python |
| Comments | `M-;` `comment-dwim`, `C-x C-;` `comment-line`, `M-j` `default-indent-new-line`, `M-x comment-region`, `M-x uncomment-region` |
| Sexps and lists | `C-M-f` `forward-sexp`, `C-M-b` `backward-sexp`, `C-M-k` `kill-sexp`, `C-M-SPC`/`C-M-@` `mark-sexp`, `C-M-t` `transpose-sexps`, `C-M-u` `backward-up-list`, `C-M-d` `down-list`, `C-M-n` `forward-list`, `C-M-p` `backward-list` |
| Defuns | `C-M-a` `beginning-of-defun`, `C-M-e` `end-of-defun`, `C-M-h` `mark-defun` |
| SQL statements | `C-M-a` `sql-beginning-of-statement`, `C-M-e` `sql-end-of-statement` |
| Filling | `M-q` `prog-fill-reindent-defun` in programming modes, `c-fill-paragraph` in C and Protobuf, `fill-paragraph` elsewhere; `C-x f` `set-fill-column` |

### Tests

- Indentation round trips (design §24.6). Committed samples must reindent
  with no changes. On the author's own corpus, at least 99% of lines must
  match for rule-based languages and 95% for generic ones; review the
  failures and turn them into cases.
- Highlight snapshots per language: the grid with faces, rendered as text.
- Sexp, defun, comment, indentation and filling cases per language, in
  the batch oracle with the author's modes loaded (`--- mode`), and
  headless tests for what the recordings miss.
- Latency with syntax on for 100 KB and 2 MB files, including a
  separate benchmark for typing a closing parenthesis (design §23).

### Exit criteria (M2)

- The author accepts the highlighting for every tier-1 language.
- The round-trip targets are met.
- Latency budgets are met with syntax on.

---

## Phase 6: Development workflow (M3)

**Goal**: the author's full `emacs -nw` workflow, so Emacs is no longer
needed.

### Work

- [x] Process table: `sh -c`, merged output, process groups, one reader
      thread per process, kill, and the running-process question on exit
      (design §18).
- [x] Format-on-save (design §19): worker thread, `C-g` and timeout (which
      cancel the save), applying a minimal diff as one undo group, error
      buffers in compilation mode, and `format-buffer`.
  - Default formatters: `goimports`, `dprint fmt --stdin FILE`,
    `pg_format -s2 -g -u1 -`, `terraform fmt -`, and
    `buildifier -type=build|bzl`.
- [x] Compilation:
  - `compile-command` from project config, with the trust prompt;
  - `*compilation*` with header, footer and mode-line status;
  - error patterns with fixtures for Go, cargo, tsc, terraform and
    buildifier;
  - `next-error`/`previous-error`, the overlay arrow, highlighting the error
    line;
  - SGR colors;
  - `compilation-window-height`.
- [x] Shell commands, including the prefix-argument variants.
- [x] Vendored grammars, regenerated by `just grammars` with a pinned
      tree-sitter CLI (design §15.1), and modes on them: go.mod
      (`godebug` and the end of the file added), go.work (`toolchain`,
      `godebug`, empty blocks, quoted paths and the end of the file
      added), Dockerfile (instructions
      split as BuildKit splits them), justfile and Protocol Buffers'
      text format (empty files, escapes and floats fixed). SQL's
      grammar is vendored too, for the Postgres and SQLite forms it
      was missing.
- [x] A mode for tree-sitter's queries, the `*.scm` files under a
      `queries` directory, indented as noel's own are.
- [x] Java, as java-ts-mode has it: highlighting, its indentation rules
      (checked against it line by line on Bazel's and Envoy's Java),
      sexp and defun motion, imenu, filling, `M-j` (c-ts-common's, for
      C too) and `jdtls`.
- [x] C++, as c++-ts-mode has it: highlighting (every character of
      317 files of Envoy's, Abseil's and BoringSSL's), c-ts-mode's
      indentation rules and c-ts-common's baseline (checked against it
      line by line on 312 of them), a `*.h` file told from C by what
      it holds, sexp and defun motion, imenu, filling, `M-j`, the
      mode's four keys, its indentation styles and `clangd`. C has the
      same rules, styles and keys, as c-ts-mode (checked line by line
      on 101 files of C).
- [x] CMake, as cmake-ts-mode has it: highlighting, its indentation
      (checked against it line by line on llama.cpp's and speedb's
      CMake), defun motion, imenu and `neocmakelsp`.
- [x] Lua, as lua-ts-mode has it: highlighting (every character's face
      checked on 2,094 files of Neovim's, awesome's, LuaRocks' and
      three more), the mode's indentation rules and c-ts-common's
      baseline (checked against it line by line on 719 of them), with
      `lua-ts-indent-continuation-lines`, sexp, list, sentence and
      defun motion, imenu, comments, filling and `lua-language-server`.
      A block still being typed, where the mode indents nothing, is
      indented by what is open around the line. Not its inferior Lua,
      its luacheck backend, or its closing of `--[[` for
      electric-pair-mode.
- [x] C#, as csharp-ts-mode has it: highlighting (every character's
      face checked on 4,276 files of Newtonsoft.Json's, Noda Time's,
      Humanizer's and six more), the mode's indentation rules
      (checked against it line by line on 2,133 of them), sexp, list,
      sentence and defun motion, imenu, comments, filling and
      `omnisharp`. Code still being typed, where the mode's rules
      reach little, is indented by the brackets open around the line,
      and verbatim and raw strings are read as the grammar reads
      them, where the mode's syntax table knows neither. Not
      csharp-mode.el's rules for `dotnet`'s and `msbuild`'s messages
      in compilation output.
- [x] Zig, noel's own mode, as Emacs has none: highlighting, `zig fmt`'s
      indentation (checked line by line on TigerBeetle's source and
      Zig's standard library), sexp and defun motion, imenu and `zls`.
- [x] Kotlin, noel's own mode (`kotlin-ts-mode`), as Emacs has no
      built-in mode: a vendored grammar with Kotlin 2's context parameters,
      `when` guards and multi-dollar strings, highlighting (KDoc, nested
      block comments, annotations, template interpolations, soft
      keywords, Markdown `kotlin`/`kt`/`kts` fences), official Kotlin
      coding-conventions indentation (4 spaces, `.kt` and `.kts` DSL;
      checked line by line on ktor's and kotlinx.coroutines' 3,735
      files, which all parse, 99.6% of the lines unchanged),
      treesit sexp/generic/defun/sentence motion, `c-ts-common` comments
      and KDoc filling, imenu, `kotlin-language-server` (eglot's row),
      and Emacs's `gradle-kotlin`/`gradle-kotlin-legacy` compilation
      error patterns.
- [x] Swift, noel's own mode (`swift-ts-mode`), as Emacs has none:
      highlighting (including doc comments, nested block comments, raw
      strings, regex literals, string interpolation and Markdown `swift`
      fences), 4-space Xcode/Swift.org indentation (switch-aligned
      `case`/`default`, unindented `#if` bodies; checked line by line on
      swift-nio's and swift-argument-parser's 729 files, 99.7% of the
      lines unchanged), structural motion with
      generic `< >` pairing, imenu, comments/filling and `sourcekit-lsp`.
- [x] Ruby, PHP, Elixir and HEEx tree-sitter modes with file detection,
      highlighting, Markdown fences, indentation, comments, filling,
      structural motion, imenu and language server selection. PHP
      includes PHPDoc highlighting and embedded HTML, JavaScript and
      CSS. HEEx expressions and Elixir's `~H` sigils highlight their
      embedded languages. Every-position tests compare all four with
      Emacs. The ignored LSP tests exercise Ruby LSP, Phpactor and
      ElixirLS on small projects.
- [x] ERB, Vue and Svelte files and Markdown fences. ERB embeds Ruby
      and HTML. Vue and Svelte support inline expressions, JavaScript
      and TypeScript scripts and CSS. All three have indentation,
      structural motion, imenu and language server selection. The
      optional LSP tests exercise editing with Herb, Vue Language Server
      and Svelte Language Server. Vue connects to a companion tsserver.
- [x] HEEx script and style trees, comments and indentation in
      template expressions, real-source tests and optional formatter
      tests for ERB, Vue and Svelte.
- [x] Nix, Dart and Scala (`nix-ts-mode`, `dart-ts-mode`, `scala-ts-mode`),
      noel's own modes as the pinned Emacs has none: file and shebang
      detection, Markdown fences, highlighting (with string
      interpolations, contextual keywords, doc comments and Scala 3
      modifiers/markers), 2-space rule-based indentation (checked line by
      line on `home-manager` and `nixfmt` for Nix, 99.99%/99.0% unchanged;
      `dart_style` and `dart_http` for Dart, 99.88%/96.63%; `scala-cli`
      and `scalafmt` for Scala, 98.70%/91.98%), comments/filling,
      structural motion, imenu, compilation error patterns (`nix`,
      `dart-analyze`, `scala3`, `sbt`), eglot server selection, and
      formatter and optional real-LSP smoke tests.
- [x] Web modes (`css-ts-mode`, `html-ts-mode`, `mhtml-ts-mode`):
      highlighting (including CSS color swatches with `css-fontify-colors`
      and `mhtml-ts-mode-css-fontify-colors`, embedded JS/JSDoc/CSS in
      `<script>`/`<style>`, and Markdown HTML blocks and `css`/`html`
      fences), indentation (with `mhtml-ts-mode-tag-relative-indent` and
      `mhtml-ts-js-css-indent-offset`), multi-parser structure motion,
      imenu (including MHTML aggregated imenu), dynamic comments and
      filling (`css-fill-paragraph`, `mhtml-ts-mode--switch-fill-defun`),
      `css-cycle-color-format` (`C-c C-f`), dynamic `HTML+`/`HTML+CSS`/
      `HTML+JS` mode line, and CSS/HTML language servers.
- [x] XML/SVG, GraphQL, SCSS, Astro, Prisma, LaTeX and Typst
      (`xml-ts-mode`, `graphql-ts-mode`, `scss-ts-mode`, `astro-ts-mode`,
      `prisma-ts-mode`, `latex-ts-mode`, `typst-ts-mode`): file detection
      and Markdown fences, ranked highlight queries, 2-space rule-based
      indentation (corpus-tested on `feathericons/feather`, `graphql-js`/
      `apollo-rs`, `twbs/bootstrap`, `withastro/starlight`,
      `prisma/prisma-examples`, `kks32/phd-thesis-template`, and
      `typstyle`), SCSS inline color swatches, `C-c C-f` color cycling and
      `<style lang="scss">` embedding in Astro/Vue/Svelte/HEEx, Astro
      embedded TypeScript frontmatter/scripts/expressions and styles,
      comments and filling, structural motion, imenu, compilation error
      patterns (`typst-header`, `typst`, `prisma`, `sass`, `astro-check`),
      eglot server selection, and headless formatter/LSP/fuzz tests.
- [x] Haskell, OCaml (`.ml` and `.mli`), Clojure, Erlang and Gleam
      (`haskell-ts-mode`, `ocaml-ts-mode`, `ocaml-interface-ts-mode`,
      `clojure-ts-mode`, `erlang-ts-mode`, `gleam-ts-mode`): file/shebang
      detection and Markdown fences, ranked highlight queries, dedicated
      rule-based indentation (corpus-tested on `tweag/ormolu`,
      `ocaml-ppx/ocamlformat`, `weavejester/cljfmt`, `WhatsApp/erlfmt`,
      and `gleam-lang/stdlib`), comments and filling, structural motion
      (including `{- -}` / `(* *)` block comments and Clojure `\(` /
      Erlang `$(` char atoms), imenu (including Erlang `name/arity`),
      compilation error patterns (`gleam-header`, `gleam`, `ocaml`,
      `clojure`, plus `gnu` for GHC/`erlc`), eglot server selection
      (`hls`/`static-ls`, `ocamllsp`, `clojure-lsp`, `elp`/`erlang_ls`,
      `gleam lsp`), and headless formatter/LSP/fuzz tests.
- [x] Shell, systems, and config modes (`fish-ts-mode`, `nu-ts-mode`,
      `odin-ts-mode`, `glsl-ts-mode`, `wgsl-ts-mode`, `cue-ts-mode`,
      `rego-ts-mode`): file/shebang detection and Markdown fences,
      vendored `fish`/`nu`/`cue`/`rego` grammars plus `tree-sitter-odin`,
      `tree-sitter-glsl`, and `tree-sitter-wesl`, ranked highlight
      queries, dedicated rule-based indentation (corpus-tested on
      `fish-shell/fish-shell`, `nushell/nushell`, `odin-lang/Odin`,
      `SaschaWillems/Vulkan`, `gfx-rs/wgpu`, `cue-lang/cue`, and
      `StyraInc/regal`), comments and filling, structural motion, imenu,
      compilation error patterns (`odin`, `fish`, `nu`, `glslang`,
      `wgsl-header`/`wgsl`, `cue`, plus `gnu` for `opa check`), eglot
      server selection (`fish-lsp start`, `nu --lsp`, `ols`,
      `glsl_analyzer`, `wgsl-analyzer`, `cue lsp`/`cuelsp`,
      `regal language-server`/`regols`), and headless formatter/LSP/fuzz
      tests.
- [x] Upgraded all remaining `IndentStrategy::Generic` modes (Bash,
      Terraform/HCL, Protobuf, TOML, Dockerfile, `go.mod`, `go.work`,
      and TextProto) to dedicated corpus-verified rule tables
      (`indent/{bash,hcl,proto,toml,dockerfile,gomod,gowork,textproto}.rs`),
      with `Dockerfile` and `go.mod` round-trip samples and fuzzer
      coverage.

### Commands

| Group | Bindings |
|---|---|
| Compilation | `M-x compile`, `M-x recompile`, `M-g n`/`M-g M-n`/``C-x ` `` `next-error`, `M-g p`/`M-g M-p` `previous-error`, `M-x first-error`. In `*compilation*`: `RET` `compile-goto-error`, `g` `recompile`, `C-c C-k` `kill-compilation`, `M-}` `compilation-next-file`, `M-{` `compilation-previous-file`, `C-c C-f` `next-error-follow-minor-mode` |
| Shell | `M-!` `shell-command`, `M-\|` `shell-command-on-region`, `M-&` `async-shell-command` |
| Formatting | `M-x format-buffer`; automatic on `C-x C-s` |
| Display | `M-x display-time-mode` |
| C and C++ | `C-c C-q` `c-ts-mode-indent-defun`, `C-c .` `c-ts-mode-set-style`, `C-c C-c` `comment-region`, `C-c C-k` `c-ts-mode-toggle-comment-style` |
| CSS, SCSS, MHTML and Astro | `C-c C-f` `css-cycle-color-format`, `M-q` `mhtml-ts-mode--switch-fill-defun` (in `mhtml-ts-mode` and `astro-ts-mode`) |
| HTML, XML, MHTML and Astro | `/` `sgml-slash`, the characters from 128 to 255 `sgml-maybe-name-self` |

### Tests

- Formatter tests with fake formatters: success, failure, timeout, huge
  diffs. Also check that point, mark and window start are preserved, and
  that one `undo` reverts the formatting.
- Error-pattern fixtures captured from real tools.
- Headless compile sessions with scripted commands (`printf` emitting
  errors), and `next-error` navigation across files.
- Oracle cases for `M-!`/`M-|` output placement.

### Exit criteria (M3)

- Two weeks of daily development in noel on the author's real projects
  (Go, TypeScript, Rust, Terraform, Bazel, SQL, YAML) without falling back
  to Emacs.
- All performance budgets (design §23) are met.

---

## Phase 7: Beyond parity (backlog)

These are prioritized after M3, based on what the author actually misses.
They are listed roughly in expected order of value.

- **LSP client**, as eglot (design §27): built, in these steps, with
  batch oracle cases for its commands (`tests/oracle/cases/lsp-*`),
  terminal oracle cases (`tests/oracle-tty/cases/lsp-*`) covering the
  mode line, flymake's margin/faces/listings, inlay hints and `*xref*`,
  headless tests against the fake server (`crates/noel-core/tests/lsp.rs`),
  and `just lsp-smoke` against installed real servers (`rust-analyzer`,
  `gopls`, `zls`, `typescript-language-server`).
  1. [x] The `noel-lsp` crate, the fake server and the oracle harness's
     `--- server` support, eglot shown to run in batch Emacs (design
     §26). Connections: `M-x eglot`, `eglot-ensure`,
     `eglot-shutdown`, `eglot-shutdown-all`, `eglot-reconnect`,
     `eglot-list-connections`, the events and stderr buffers, the mode
     line. Text synchronization in UTF-8, UTF-32 and UTF-16 (ropey's
     `metric_utf16`).
  2. [x] Cross-references: `M-.` `xref-find-definitions`, `M-,`
     `xref-go-back`, `C-M-,` `xref-go-forward`, `M-?`
     `xref-find-references`, `C-M-.` `xref-find-apropos`, `C-x 4 .`,
     `M-g .` `xref-find-by-kind`, `*xref*`, and
     `xref-query-replace-in-results` (`r`).
  3. [x] Diagnostics: push (`publishDiagnostics`) and pull
     (`textDocument/diagnostic` with `resultId`), flymake's faces, with
     wavy underlines where terminfo has `Smulx` or `Su`, the margin
     indicators, the mode-line counters,
     `flymake-goto-next-error`/`-prev-error`, and the
     `flymake-show-buffer-diagnostics` and
     `flymake-show-project-diagnostics` listings, through which
     diagnostics reach `next-error`.
  4. [x] eldoc: hover, signature help and the symbol highlight after
     `eldoc-idle-delay`, `C-h .` `eldoc-doc-buffer`. `C-M-i`
     `completion-at-point` with `completion-in-region-mode`.
  5. [x] `refactor-rename`, `refactor` and its kind commands,
     `eglot-format-buffer`, `eglot-format`, on-type formatting,
     `format-on-save = { eglot = true }`, imenu from document symbols.
  6. [x] Semantic tokens, inlay hints, progress in the mode line,
     watched files (inotify on Linux, FSEvents on macOS).
- **Dired** ([design §17.6](design.md#176-dired)) supports local
  directory visits, marks and flags, file operations, viewing, searching
  and query replacement. The [command inventory](commands.md) lists the
  registered commands. Writable Dired and inserted subdirectories remain
  possible follow-ups.
- **Release terminal tests** and [command coverage](testing-coverage.md)
  exercise the binary and measure which workflows reach each command.
- **Fuzzing** (design §24.9): built. `just fuzz` types random keys,
  commands, pastes and resizes at the headless editor, and `cargo test`
  runs 64 such sessions. `just oracle-fuzz` uses a persistent Emacs
  worker (`--serve`) to test random key sequences across selectable
  profiles (`NOEL_FUZZ_PROFILE=text|modes|minibuffer|windows|all|expanded|languages|workflows`) and
  minimizes each divergence into a standalone oracle case.
  `just regex-fuzz` runs panic and differential fuzzing of the Emacs
  regex translator against `/opt/bin/emacs`.
- **Redisplay scroll optimization**: built. `noel-tty`'s grid renderer
  detects vertically shifted row blocks by row hash and emits
  `DECSTBM` + `SU`/`SD` scroll regions, repainting only uncovered rows
  (design §13.8), verified with a `vt100` terminal emulator test suite.
- **Highlight cache**: built. Per-window `Arc`-shared `HighlightCache`
  keyed on buffer, syntax generation, query generation, visible range,
  theme, and highlight toggle avoids re-running tree-sitter highlight
  queries on unchanged cursor motion.
- **Language injections** are built for SQL strings in Go, Rust,
  JavaScript, TypeScript, TSX, Python, Ruby, PHP and Elixir, and for
  Markdown fences (design §15.4).
- **Markdown commands** are built, including code block xref (`M-.`),
  CSV and TSV table conversion and export, and `markdown-ts-view-mode`
  (design §15.4).
- **PTYs for subprocesses** are built. Asynchronous shell commands and
  compilations use a PTY for output by default (design §18).
- **Regex backreferences** are built. Patterns with `\1`–`\9` use
  `fancy-regex` on the search region (design §8.6).
- **Undo within the region**: built. `undo` with an active region or
  non-numeric prefix argument (`C-u`, `M--`) filters and coordinate-maps
  the undo list to the region (design §8.4), including `undo-redo`
  (`Redo in region`), empty-region handling and combined comment
  changes, verified by batch oracle cases and differential fuzzing.
- **Scripting**, by embedding an existing language such as Steel, only if a
  concrete need appears that configuration can't meet.

## Not planned

These are the non-goals in design §2.2:

- Emacs Lisp and Emacs packages.
- GUI, multiple frames, menus, images.
- Right-to-left text, input methods, coding systems other than UTF-8.
- TRAMP, package management, Customize, Info, Org, Gnus.
- File locking, backup files.
- Mouse support.
- Emacs features the author doesn't use: `M-x shell`, VC, `M-x man`,
  `M-x grep`, bookmarks, persistent minibuffer history.
