# Noel 0.2.0 and the Emacs terminal experience

Review of [98114e6](https://github.com/grosskur/noel/commit/98114e64b1973877dec18a21078d90da7c49ecd7) on 2026-12-20.
The behavioral reference is GNU Emacs 32.0.50 at
[2f9a4fde](../third_party/emacs-version.txt), with Tree-sitter 0.27.1.
I reviewed the source and ran the checks on x86-64 Linux with Rust 1.99.0.

**Keep the architecture. Spend the next milestone on protecting edits and
matching the commands already in daily use.** Ordinary text editing, window
layout and the syntax display are remarkably close on the tested paths.
The most consequential differences occur when a command hands control to
another command, a buffer changes while work is pending, or two editor
sessions share a file.

| Decision | Evidence |
|---|---|
| [Protect edits first](#fix-these-first) | An extra key binding can suppress saving. Two sessions can delete each other's recovery data. Recursive replacement can target the wrong text. |
| [Focus compatibility work on editing code](#how-close-is-the-implementation) | In 3,956 comparable generated sessions, 57 differed. Language modes accounted for 55 of them. |
| [Borrow selectively](#what-to-borrow-from-helix-and-romacs) | Helix offers a model for grouping edits and cancelling work. Romacs offers a model for recovery and for testing accepted differences. |
| [Set the next feature boundary](#suggested-release-sequence) | Fill the missing everyday bindings, then implement narrowing. Keep configuration declarative and commands in Rust. |

The three [roadmap milestones](roadmap.md#overview) have working
implementations, from plain text through code editing and compilation.
Much of [phase 7](roadmap.md#phase-7-beyond-parity-backlog) is also
implemented, including an Eglot-style LSP client, language injections,
PTY output for subprocesses, region undo, scroll optimization and fuzzing.
The roadmap is useful as an inventory. Its phase titles and size estimates
are a poor guide to which behaviors still need work.

## What the promise means

[The design](design.md#2-goals-and-non-goals) targets the
[roadmap's command inventory](roadmap.md), with a deterministic approximation
of `emacs -nw -Q`, selected tree-sitter modes and author-specific modes.
The [README](../README.md) opens with a broader claim. I would describe the
current release as **a Rust terminal editor with Emacs-compatible editing,
tested against a pinned GNU Emacs, with no Lisp runtime**.

There are three independent decisions here.

- **No Elisp at runtime is already true.** Rust implements commands, dispatch,
  the minibuffer, configuration and redisplay. The tracked Elisp programs are
  test and comparison tools. Keep the independent oracle. A user installing
  Noel does not need Emacs. If even test-only Lisp is excluded, preserving the
  same observability into Emacs state becomes substantially harder.
- **Rust throughout the executable is a stricter requirement.** The
  [workspace](../Cargo.toml) links Tree-sitter and native grammar parsers and
  scanners. Twelve generated `parser.c` files are tracked under
  [the vendored grammars](../third_party/grammars/), with other grammars coming
  from dependencies. The Linux release built here is one 77.9 MiB executable
  with dynamic system dependencies including libc, libm and libgcc_s.
  Bundling grammars and fully static linkage are separate properties. I would
  keep the native parsing boundary for parity. If zero bundled C is essential,
  first measure a plain-text build with syntax disabled at compile time.
  Feature gating touches the core's language and structure APIs. Replacing
  parsers while retaining the same syntax trees is a separate project.
- **Identical UX needs a named reference.** For each supported command, compare
  the visible result, point, mark, kill ring, undo, prompts, windows and files.
  Keep a separate list for intentional improvements and another for missing
  workflows. Preserve UTF-8-only input, terminal-only operation and one frame
  if those are still the desired constraints. Scratch mode, disabled backup
  and lock files, nonrecursive minibuffers, mode selection and fewer `M-x`
  candidates already make a literal replica of stock Emacs impossible under
  today's scope.

## Fix these first

The inputs below used temporary files. Unless marked otherwise, the behavior
was reproduced against the pinned oracle. All proposed changes are recommendations.

### 1. An extra key binding can silently discard an edit

Start at the beginning of `foo foo` in a saved text file. Type
`X C-x ~ C-x C-s`. Emacs reports an undefined binding and then writes
`Xfoo foo`. Noel clears the modified flag and reports that there is nothing
to save. Disk still contains `foo foo`. With `C-x C-c` in place of save,
Noel exits successfully without a save question.

[The global map](../crates/noel-core/src/keymaps.rs#L222) binds both
`C-x ~` and `M-~` to [`not-modified`](../crates/noel-core/src/commands/buffers.rs#L580).
[Save](../crates/noel-core/src/commands/files.rs#L183) trusts that flag.
Keep `M-~`, remove `C-x ~` and pin both paths, including what happens on
save and exit. Include unexpected *extra* bindings in keymap comparisons.

Until then I verified this optional user-config mitigation. It preserves
the edit and lets the subsequent save write it. It suppresses the undefined-key
message. Merge the entry into an existing `[keys.global]` table if present.

```toml
[keys.global]
"C-x ~" = "ignore"
```

### 2. Two sessions can overwrite and delete each other's recovery data

I opened the same file in two independent headless editors sharing a state
directory. A auto-saved `AAAbase`. B emergency-saved `BBBbase` and stopped.
A saved normally. The file contained A's version and B's recovery file was
gone. Both editors had used the same [path-based name](../crates/noel-core/src/files.rs#L695).
The [atomic write](../crates/noel-core/src/files.rs#L758) protected each
individual copy, but [cleanup](../crates/noel-core/src/files.rs#L783) removed
whatever occupied that path. Emergency saving also filters out buffers with
no visited file, including a modified `*scratch*`.

Use a private, unique session directory and a per-file identity within it.
Persist the original path, original file stamp, save time and session ID.
On ordinary save, remove only that session's copy. Let `recover-this-file`
offer multiple surviving versions, including older copies when another
session has since saved. Retain discovery of existing recovery files. Test
two sessions, a crash, a stale copy and two paths to the same file. Decide
separately whether unnamed buffers should be recoverable.

### 3. Recursive editing during query-replace can change the wrong text

From the start of `foo foo`, type `M-% foo RET bar RET`, then one row below.
Each run starts fresh.

| Remaining keys | Emacs | Noel |
|---|---|---|
| `C-r C-M-c !` | `bar bar` | `!foo foo` |
| `C-w X C-M-c !` | `X bar` | `X! foo` |
| `C-r M-x exit-recursive-edit RET !` | `bar bar` | `bar bar` |
| `C-r X M-x exit-recursive-edit RET !` | `Bar bar` | `Baro bar` |
| `C-r éé M-x exit-recursive-edit RET !` | `bar bar` | Caught panic on invalid UTF-8 byte position 3, then `éé!foo foo` |
| `C-r M-x abort-recursive-edit RET !` | `!foo foo` | `bar bar` |

The [help text](../crates/noel-core/src/replace.rs#L891) advertises
`C-M-c` and [the command exists](../crates/noel-core/src/commands/control.rs#L328),
but the global binding is missing. The named exit isolates a second issue.
[The replacement loop](../crates/noel-core/src/replace.rs#L723) keeps byte
positions across arbitrary edits, discards the nested loop's result and
clamps an old offset to the new length. That offset can now lie inside a
character. The invariant in [`Text::set_point`](../crates/noel-text/src/text.rs#L503)
correctly catches it. The editor survives the panic.

Fix the binding, abort propagation and range tracking together. Track the
origin buffer, use markers with tested insertion behavior, and revalidate
the match and captures after returning. Test deletion, insertion at both
ends, regexp replacement, switching or killing the buffer, and undo. Merely
rounding a byte offset would still leave the incorrect replacement.

### 4. Bound the matching-paren work on every key

The standard headless fuzzer exceeded its 60-second quit limit in one of
2,000 sessions. In isolation that seed finished in 54.57 seconds, with the
watchdog sending quit. This is a severe stall. I did not establish an
infinite loop.

I reduced the slow operation to a release harness at 40×10 visiting
`Main.scala` containing `x` and a newline. Move with `C-e`, then type
`C-u 94099 }`. The count is extreme but the resulting file is under 100 KB.

| Closing braces inserted | Defaults | `blink-matching-paren` off |
|---:|---:|---:|
| 1,000 | 6.1 ms | 2.8 ms |
| 10,000 | 232 ms | 56 ms |
| 30,000 | 1.60 s | 72 ms |
| 94,099 | 14.58 s | 62 ms |

Turning off electric indentation alone still took 14.43 seconds at the last
size. A sampled stack went through [`blink_matching_open`](../crates/noel-core/src/commands/edit.rs#L393),
[`ts_prefix`](../crates/noel-syntax/src/structure/treesit.rs#L2771) and
[`parse_range`](../crates/noel-syntax/src/parse.rs#L472) into the Scala
scanner. The prefix parse has a 1 ms budget only above 1 MiB. The normal
[display parse budget](../crates/noel-syntax/src/parse.rs#L114) cannot
protect that separate call.

Set a foreground deadline independently of total file size, check quit
where the parser yields, and skip optional feedback if a bounded fallback
is unavailable. Test malformed long lines in a subprocess with an external
timeout. Measure the time to process the next key too. A background parse
may still be running after the command returns.

### 5. Multi-file edits can fail halfway through

In a release harness, I passed an ordered workspace edit to
[`apply_workspace_edit`](../crates/noel-core/src/lsp/refactor.rs#L460).
Both files were already open. The first was writable and the second
read-only. Noel returned an error for B after modifying A in memory.
Neither file was automatically saved. This is a robustness finding, with
no claim about what Eglot would do in the same situation.

[The preflight](../crates/noel-core/src/lsp/refactor.rs#L498) protects
some deletes. Other checks happen as each operation runs. For text-only
edits, resolve targets and check writability, negotiated column encoding,
versions, overlapping ranges and pending changes before the first mutation.
Recheck after any prompt. Preserve one Emacs undo group per affected buffer.
Handle create, rename and delete as a separate ordered plan, and explicitly
report any partially applied operations if the filesystem fails.

## Where muscle memory breaks

I queried the pinned Emacs in text mode for lowercase letters after
`C-`, `M-`, `C-M-`, `C-x`, `C-x C-`, `C-x 4`, `C-x p`, `M-g`, `M-s` and
`C-h`. Of 149 direct command bindings, 114 had the same command name in
Noel's default global map, 34 were absent and one differed (`C-M-l`).
This normalizes Tab and Return spellings, excludes prefix maps and includes
intentional non-goals. It measures one slice of discoverability. I also
checked in the other direction and tested selected findings through a real
pseudo-terminal.

| Workflow | Current difference and recommended action |
|---|---|
| Sentence kills | `M-k` and `C-x DEL` are undefined. Implement `kill-sentence` and `backward-kill-sentence` using the existing sentence motion and kill appending logic. Exercise negative and repeated arguments. |
| Return to previous work | `C-x C-SPC` is undefined. Add `pop-global-mark` alongside the buffer-local ring. Exercise jumps across files and dead buffers. |
| Window commands | `C-M-l` runs `redraw-display` instead of `reposition-window`. `M-<home>` and `M-<end>` move in the selected window instead of the other window. Test two windows showing the same buffer with different points. |
| Open a file | `C-x 4 r` is missing. Visiting `sub/a.txt` with no `sub` directory explicitly recommends `M-x make-directory RET RET`, which yields `[No match]`. Implement the command or correct the [prompt](../crates/noel-core/src/files.rs#L225). |
| Composed text | Start before `e` + U+0301 + `bc`. With `C-f x` the accent stays on `e` in Emacs and moves to `x` in Noel. With `C-d` Emacs leaves the combining mark and Noel removes it. With `M-1 C-d` the kill rings differ too. Batch motion also split a skin-tone sequence and a ZWJ family in Noel. |
| Paragraph filling | With `Wait…` and `Next.` on separate lines, `M-q` joins them with two spaces in Emacs and one in Noel. The same happens for `‽`. [Sentence motion](../crates/noel-core/src/commands/motion.rs#L778) recognizes both, [filling](../crates/noel-core/src/commands/fill.rs#L86) does not. Share the mode-aware boundary rules. |
| Longer editing sessions | `C-x q` (`kbd-macro-query`), `C-x C-n` (`set-goal-column`) and narrowing are absent. Emacs initially prompts for the disabled goal-column and region-narrowing commands. Use Noel's [existing disabled-command support](../crates/noel-core/src/commands/novice.rs) when adding them. |

For Unicode, distinguish the positions a movement visits from the characters
a deletion removes and the cells a terminal draws. Today
[`move_chars`](../crates/noel-core/src/commands/motion.rs#L157) steps by
Unicode scalar, while [`delete_char`](../crates/noel-core/src/commands/edit.rs#L639)
steps by grapheme forward and scalar backward. Pin the command-specific
rules for `C-f`, `C-b`, `C-d`, `DEL`, transpose, prefixes, region and undo.
Keep byte offsets internally.

**Next substantial features.** I would put narrowing first among features
that require new editor state. Represent the accessible interval with
moving endpoints. Apply it consistently to motion, search, replace,
redisplay and region commands. Saving must still write the full buffer.
Then reconsider `occur` and `C-x p g`, reusing the existing result buffers
and navigation. Registers and rectangles would come next for users of
`C-x r`. Those last groups cross [current scope decisions](roadmap.md#not-planned).
Dired is a larger, independent choice if opening directories is important.
I would leave packages, an evaluator, a GUI and bidirectional editing out
of this milestone.

## How close is the implementation?

### What the tests establish

| Check | Result at the reviewed commit |
|---|---|
| `just check` | Formatting, Clippy, layering and workspace tests passed. 724 Rust tests passed, 35 ignored. The corpus runners count as individual Rust tests. |
| [Batch oracle](../tests/oracle/README.md) | 2,380 exact matches across the recorded fields, 32 listed differences, 2,412 cases total. |
| [Terminal oracle](../tests/oracle-tty/README.md) | 205 exact matches of normalized screen, cursor and attributes, 12 listed differences, 217 cases total. These use the headless core against recordings. |
| Fresh regex fuzzing | 2,000 cases matched. The [fixed corpus](../tests/regex/known-divergences.txt) separately lists three exceptions for point, character categories and syntax classes. |
| [Highlight comparison](../crates/noel-syntax/tests/highlight.rs#L275) | 99.6% agreement by appearance on eligible non-whitespace characters in 29 samples. The lowest were `schema.sql` at 93.8% and `main.tf` at 98.7%. This comparison normalizes faces and excludes known stray HTML captures. |
| Live language servers | `gopls` and `zls` passed. Rust Analyzer initially failed to report the undefined call. With `RUSTUP_TOOLCHAIN=1.99.0` all three passed. The other 21 smoke tests returned early for unavailable tools. The toolchain changed the outcome, but the precise failure mechanism remains unconfirmed. |

The release registry contains **442 command specifications, 274 explicit
global bindings and 66 language variants**. This includes internal commands
and excludes the debug-only panic command. The printable-character default,
local maps and aliases matter separately. Only `help` is an alias in the
default registry. Both editors return `[No match]` for `M-x qrr RET` under
these defaults. The roadmap should identify `qrr` as a configuration example.

I instrumented temporary copies of the two oracle runners to inspect
`lossage` and command history after each case. I observed 349 release
command names, including 182 of the 192 distinct globally bound commands.
63 names appeared in just one case. This is a lower bound on dispatch
across those suites. History is bounded, direct function calls can bypass
it, and separate headless tests cover additional behavior. A command
appearing in history also does not prove that its result was asserted.
The absence of `not-modified` and `exit-recursive-edit` was especially
useful given the failures above.

### Independent checks beyond the committed cases

**Generated sessions.** `just oracle-fuzz 4000 2026122000` reported 57
differences, reduced to 53 distinct pairs of mode and key sequence. I also
replayed each original seed with a fresh oracle process, instrumenting the
runner outside the repository to separate skipped comparisons.

| Fixture | Agreed | Differed | Withheld for width | No usable expectation |
|---|---:|---:|---:|---:|
| Text-mode fixtures, including window and minibuffer sequences | 2,938 | 2 | 28 | 16 |
| Language-mode fixtures | 961 | 55 | 0 | 0 |
| Total | 3,899 | 57 | 28 | 16 |

These are sampled sequences from a small fixture and key vocabulary.
They cannot measure the share of the entire Emacs interface implemented.
The randomized comparison uses the batch oracle even for window sequences.
[The comparator](../crates/noel-core/tests/oracle.rs#L1038) returns an empty
diff on missing expectations or lines reaching 72 characters. Count these
outcomes explicitly. Keep the existing fresh-process confirmation. The
persistent worker produced extra preliminary mismatches in a separate run.

The generator reached 18 language modes. Ruby accounted for 11 differences
in 49 sessions, TypeScript for 7 in 64. Several Ruby sessions exposed the
same fill behavior. Group the findings by behavior and prioritize by
the consequences for the user.

Of the 53 reductions, 46 changed text. 44 involved a return, indent, comment
newline or fill key (`RET`, `TAB`, `C-j`, `M-j`, `C-M-\` or `M-q`).
These are promising areas to investigate, with the caveat that the generator
deliberately favors those keys. The most useful starting seeds are below.

| Seed | Reduced behavior | Disposition |
|---|---|---|
| `2026124833` | In text mode, `M-> C-M-p C-k M-q C-/ C-f C-/ C-y M-y M-y` puts the yanked text on opposite sides of a phrase. | The first disagreement is point after the second undo, before the yank. See the reduction below. |
| `2026123934` | `M-j M-q` immediately after `…` loses a sentence space. | Use the smaller two-line example above. |
| `2026124091` | In Python, `RET` after `return a +` and before ` b` inside a nested block puts `b` at column 4 in Emacs and 8 in Noel. | Check indentation while a statement is incomplete. |
| `2026122907` | Ruby `M-q` collapses the class body to one line in the oracle. Noel preserves the multi-line code. Five cases reduced to Ruby `M-q`. | Preserve the code by default and explicitly decide whether strict compatibility should reproduce this. |
| `2026125875` | In C, `M-; M-q` leaves identical text but point is one character later in Noel. | Add a point assertion and an immediate insertion. |

I replayed all ten prefixes of the first sequence. After seven commands the
text still agrees, but Emacs reports position 70 and Noel reports 78
(one-based oracle positions). Set `fill-column` to 8 and start after the
trailing space in `one two three `, followed by a blank line. Type
`M-q C-/ C-f C-/ x`. The first line is `one two` in both. The second line
is `xthree` in Emacs and `threex` in Noel. In 20 small variations with
trailing whitespace, all 20 differed. A companion set of 20 without it
matched. Inspect the order of [line breaking and trimming the tail](../crates/noel-core/src/commands/fill.rs#L440)
when recording the position for redo.

The [existing batch differences](../tests/oracle/known-divergences.txt)
include preserving Python and YAML structure, indentation on incomplete
code, Markdown behavior, and an isearch word-toggle difference. Preserve
documented choices that protect code. Make the compatibility cost visible.
The [terminal list](../tests/oracle-tty/known-divergences.txt) also includes
help content, completion inventories and faces. A different help paragraph
should never excuse an unrelated cursor regression.

**Release binary.** I drove the built executable through the PTY runner for
144 previously recorded cases with a `.txt` first file, no explicit mode,
settings, server or mark, and no listed exception. It matched screen text
and cursor in 138. Rechecking the six differences with 2.65 seconds of
final quiet instead of 0.5 resolved four transient messages. The remaining
two showed identical text and different starting cursor columns on controls
and combining marks. The [runner](../crates/noel-oracle/src/tty.rs#L283)
counts characters to synthesize `+LINE:COL` and
[Noel startup](../crates/noel-core/src/testing.rs#L416) uses display columns.
I then gave both executables identical position arguments, bypassing the
Emacs harness. Both placed the cursor at zero-based column 8 for combining
marks and 7 for controls. Fix the PTY starting position setup. These two
cases provide no evidence of a Noel rendering defect. The 144-case
comparison omitted attributes.

**Stock terminal startup is visibly different.** With the same arguments
in the same pseudo-terminal, unmodified `emacs -nw -Q` displayed a menu
row, a startup message and a light mode line. Noel began on row zero with
a dark mode line. The [terminal harness](../tests/oracle-tty/harness-tty.el#L41)
disables the menu, clears the message and forces a dark background. It
also overrides mode selection. Keep the deterministic tests and add a
small suite that starts both binaries directly. Include empty startup,
file opening by extension, paste, terminal resize, suspend and resume,
and quit with unsaved work. Exercise conventional xterm input and the
[Kitty keyboard protocol](../crates/noel-tty/src/input.rs#L225) separately.

### Performance and architecture

Three runs of the optimized [keystroke benchmark](../crates/noel-tty/benches/latency.rs)
met its displayed frame budgets on this host. Selected p99 ranges were
0.58–0.81 ms for 100 KB of text, 0.64–0.66 ms for 10 MB of text,
1.44–1.67 ms for highlighted 100 KB Rust, 4.38–4.42 ms for highlighted
2 MB Rust, and 6.07–6.73 ms for typing `)` in 2 MB Rust. The benchmark
ends at rendered bytes in memory. Its startup measurement creates a harness
inside an existing process. Actual terminal flush, cold process launch,
memory budgets and interactive remote latency remain unmeasured. Budget
overruns print a warning without failing the benchmark.

A fast frame can display a tree that is still catching up. In the 2 MB Rust
syntax benchmark 118 of 500 edits left parsing pending. For that subset,
time to a current tree was 11.82 ms at p50 and 93.64 ms at p99 in one run.
Keep tracking both frame time and time to current syntax. Add runs with
a live server, malformed input, many open buffers and process output.

The strongest design choices are worth preserving.

- [`noel-text`](../crates/noel-text/src/text.rs#L321) validates byte positions
  and records marker, [linear undo](../crates/noel-text/src/undo.rs), change
  log and LSP state at mutation time. The real query-replace failure illustrates
  the benefit of the always-on position checks.
- [The editor loop](../crates/noel-core/src/editor/command_loop.rs#L401)
  owns mutable state and supports nested reads. [The terminal adapter](../crates/noel-tty/src/input.rs)
  converts events, while the [renderer tests](../crates/noel-tty/tests/render_vt100.rs)
  verify grids in a terminal emulator. Keep the layering check.
- [Incremental syntax](../crates/noel-syntax/src/parse.rs#L361) already uses
  snapshots, generation tracking and edit replay. [Eldoc](../crates/noel-core/src/lsp/eldoc.rs#L511)
  checks point and tick. [Decorations](../crates/noel-core/src/lsp/decorations.rs#L302)
  check versions and pending edits. Build on these checks.
- The design's promise that the main thread never waits for I/O is too broad.
  [Reading](../crates/noel-core/src/files.rs#L96), [writing and syncing](../crates/noel-core/src/files.rs#L586)
  and [non-Git directory walks](../crates/noel-core/src/commands/project.rs#L300)
  can block it. Measure these paths with slow storage. Move slow reads and
  walks to cancellable workers first. Serialize writes per destination and
  preserve [the before-and-after file stamp checks](../crates/noel-core/src/commands/files.rs#L231).
  Default in-place saving preserves links but a failed write after truncation
  risks the old contents. Test short writes and disk-full failures before
  changing the default to the existing rename-based precious-save path.

## What to borrow from Helix and Romacs

I reviewed source snapshots of [Helix at ffcec2e](https://github.com/helix-editor/helix/tree/ffcec2edeb996a0169ca50e5d3e707cf1a1fb4b4)
and [Romacs at ce06d93](https://github.com/romacs-org/romacs/tree/ce06d93f273ce838a4d10c36e9e36395c48fec3e).
These are design comparisons. I did not benchmark either editor against Noel.

### Helix

1. **Adopt a small representation for batches of edits.** Helix
   [change sets and transactions](https://github.com/helix-editor/helix/blob/ffcec2edeb996a0169ca50e5d3e707cf1a1fb4b4/helix-core/src/transaction.rs#L73)
   describe changes, map positions with an explicit choice of side at an
   insertion, compose changes and invert them. This is useful for formatting
   and LSP. In Noel, prepare a sorted set of non-overlapping byte ranges
   against a known version of each buffer. Validate the whole request,
   apply each document's replacements from the end through `Text::replace`
   and retain the existing markers and undo records. A batch for one
   document alone cannot make a multi-file request atomic. Keep
   [Helix's multiple selections](https://github.com/helix-editor/helix/blob/ffcec2edeb996a0169ca50e5d3e707cf1a1fb4b4/helix-core/src/selection.rs)
   and [revision tree](https://github.com/helix-editor/helix/blob/ffcec2edeb996a0169ca50e5d3e707cf1a1fb4b4/helix-core/src/history.rs#L14)
   out of Noel's command model. Emacs point, mark, repeated undo and
   undo-in-region are observable semantics.
2. **Make cancellation reusable.** Helix's
   [task controller](https://github.com/helix-editor/helix/blob/ffcec2edeb996a0169ca50e5d3e707cf1a1fb4b4/helix-event/src/cancel.rs#L119)
   cancels older requests when restarted or dropped. A similar Rust helper
   could own a generation for each buffer and kind of request. Start with
   asynchronous project walks and documentation at point. Drop obsolete
   results even if a server ignores cancellation. Keep deadlines inside
   synchronous parser calls as well. A cancellation token cannot interrupt
   code that never checks it.
3. **Add a diagnostic command for language support.** Helix has
   [typed language configuration](https://github.com/helix-editor/helix/blob/ffcec2edeb996a0169ca50e5d3e707cf1a1fb4b4/helix-core/src/syntax/config.rs#L15)
   and [per-language health checks](https://github.com/helix-editor/helix/blob/ffcec2edeb996a0169ca50e5d3e707cf1a1fb4b4/helix-term/src/health.rs#L289).
   Extend Noel's `--check-config` with `noel --health [FILE]`. Report the
   selected mode, grammar, query overrides, configuration sources, trust
   decision, and resolved server and formatter paths without executing
   project commands. The local smoke test skipped 21 tools and still
   printed 24 passes on the successful run. Print separate counts for
   exercised and unavailable servers.
4. **Use the save path and layout as design references.** Helix
   [accounts for links when making a temporary backup](https://github.com/helix-editor/helix/blob/ffcec2edeb996a0169ca50e5d3e707cf1a1fb4b4/helix-view/src/document.rs#L1159).
   Test which inode survives a failed save, permissions, symlinks and
   hardlinks in Noel before choosing a policy. Helix also projects
   [annotations](https://github.com/helix-editor/helix/blob/ffcec2edeb996a0169ca50e5d3e707cf1a1fb4b4/helix-core/src/text_annotations.rs)
   through a [grapheme and wrapping iterator](https://github.com/helix-editor/helix/blob/ffcec2edeb996a0169ca50e5d3e707cf1a1fb4b4/helix-core/src/doc_formatter.rs).
   Noel's [layout code](../crates/noel-core/src/display/layout.rs#L108)
   already aligns folds, display substitutions and inlay hints. As more
   decorations arrive, make rendering, vertical motion and cursor lookup
   share that projection. Keep text-command boundaries independently testable.

### Romacs

1. **Adopt session ownership of recovery data.** The
   [Romacs checkpoint writer](https://github.com/romacs-org/romacs/blob/ce06d93f273ce838a4d10c36e9e36395c48fec3e/lisp/session/restart/romacs-checkpoint-write.el#L6)
   keeps private session checkpoints, records the writer and excludes
   sensitive buffers. Apply the ownership principle to Noel's existing
   per-file recovery. A complete session serializer can wait. This would
   directly prevent the two-editor loss above.
2. **Specify the exact accepted difference.** Romacs pairs the GNU result
   with the alternative it expects and the reason in its
   [divergence ledger](https://github.com/romacs-org/romacs/blob/ce06d93f273ce838a4d10c36e9e36395c48fec3e/ledger/divergences/D001.md).
   Noel's [batch](../crates/noel-core/tests/oracle.rs#L325) and
   [terminal](../crates/noel-core/tests/oracle_tty.rs#L245) runners catch a
   listed case that starts matching, but currently accept any remaining
   difference in that case. They also skip unreadable recordings. Use the
   [existing Imenu precedent](../crates/noel-syntax/tests/imenu.rs#L90).
   Keep the GNU recording and apply only a documented, exact substitution
   for each intentional difference. Fail on changed input to the
   substitution, unexpected fields, missing recordings and orphaned entries.
   Test this by changing only point in a case with an accepted text change.
3. **Compare incremental redisplay with a fresh layout.** Romacs
   [generates frames and sequences of edits](https://github.com/romacs-org/romacs/blob/ce06d93f273ce838a4d10c36e9e36395c48fec3e/crates/romacs-layout/src/differential_tests.rs#L1)
   and compares cached results with a full layout. Add the same check one
   layer above Noel's existing VT emulator tests. At a fixed time and
   syntax generation, compare grid cells, attributes, cursor and window
   starts with caches enabled and cleared after each edit, split, resize,
   fold and inlay update. This catches stale state even when the terminal
   correctly paints the supplied grid.
4. **Reject work aimed at an old buffer.** Romacs
   [checks both the buffer incarnation and the base version](https://github.com/romacs-org/romacs/blob/ce06d93f273ce838a4d10c36e9e36395c48fec3e/crates/romacs-store/src/store.rs#L190)
   before committing. Check Noel's buffer identity and modification tick
   after a wait or recursive edit. Include the server generation for LSP
   requests. Test killing a buffer and opening the same path while a result
   is in flight. This needs no change of rope implementation.

The [Romacs architecture](https://github.com/romacs-org/romacs/blob/ce06d93f273ce838a4d10c36e9e36395c48fec3e/ARCHITECTURE.md)
serves Elisp programs and a GPU window. A VM, runtime package compatibility
and a graphical frontend would pull Noel away from its purpose. Keep
extensions as Rust commands. The most useful next customization is named
keymaps with per-mode overrides and explicit unbinding. Today the
[config parser](../crates/noel-core/src/config.rs#L166) accepts only
`[keys.global]` for keys. Resolve conflicts in `--check-config` and show
the effective binding and its source in help. That addresses a common
init-file use case without introducing a scripting language.

## Suggested release sequence

| Order | Work | Evidence to require before moving on |
|---|---|---|
| 1. Protect edits | Remove the accidental binding, isolate recovery, fix nested replacement, bound paren matching and validate multi-file text edits. | Save and exit tests inspect disk. Both sessions can recover after a crash. No panic, wrong replacement or silent partial text edit. The Scala reproducer returns promptly and accepts the next key. |
| 2. Make failures specific | Tighten the 44 listed batch and terminal exceptions, count skips, fix PTY starting positions and check keymaps both ways. | A new difference in an exempt case fails the suite. Every generated seed has a recorded outcome. Every new command has an oracle case or a documented headless test. |
| 3. Close daily editing gaps | Fix composed text, fill and undo, then sentence kills, global mark, other-window keys and directory creation. Group the language findings by indentation, filling and comments. | Rerun the failing cases, add follow-up edits and undo, then run fresh fuzz seeds. Record deliberate mode differences explicitly. |
| 4. Expand scope deliberately | Implement narrowing end to end, add language diagnostics and mode-specific keys, then revisit search results and registers. | Compare real sessions in the supported terminals and modes. Publish the supported command inventory and intentional exceptions with each release. |

## Reproduction and limits

The principal commands used in this checkout were

```sh
just check
cargo build --release --locked -p noel
just bench
just fuzz 2000 2026122000
just fuzz 1 2026123497
just oracle-fuzz 4000 2026122000
just regex-fuzz 2000 2026122000
RUSTUP_TOOLCHAIN=1.99.0 just lsp-smoke
cargo test -p noel-syntax --test highlight -- --ignored --nocapture emacs_agreement_report
```

The longer fuzz commands can fail by design when a discrepancy is found.
Run them individually. Timing and tool availability are host-dependent.
This review used Linux, a pseudo-terminal and the pinned oracle. It
does not establish macOS behavior, keyboard encoding across terminal
emulators or multiplexers, or compatibility with personal init files.

The separate local evidence archive `target/noel-review-98114e6.zip`
includes the confirmed and reduced sequences, targeted recordings,
prefix-by-prefix replay, command inventory, probe sources and logs.
An independent replay reproduced all 57 original differences and all 53
reductions. The deliberately selected probes differed in 31 of 35 batch
cases and 24 of 26 PTY cases. Those probes include missing commands and
controls. They are useful regression candidates, unsuitable for estimating
a parity percentage. The archive is an ignored build artifact and
`cargo clean` removes it. The review leaves editor behavior, configuration
and checked-in oracle data unchanged.
