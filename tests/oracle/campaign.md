# Batch compatibility campaign, December 2026

The pinned GNU Emacs (`2f9a4fdea39a`) returned **100,443 recordings**
from 100,500 consecutive new sessions. Another 4,000 sessions replayed
the original review range. All inputs and both available results were
retained per seed. A missing result is a failed check. A reviewed
difference is counted separately and requires the exact input, recorded
state and previously accepted field changes.

The [language-mode follow-up](#language-mode-follow-up) replays the
same inputs after the fixes to HCL, Terraform, Bazel, Protobuf and
Diff. The initial campaign results below are preserved for comparison.

## Original 4,000

The `all` profile reproduced seeds 2026122000–2026125999 with the
original generator. Previously 28 results were withheld because an edit
made a line at least 72 characters long. Both batch editors already
navigate unwrapped logical lines, so these cases can be compared directly.
Another 16 ended during query replace. The harness now captures the
pending question immediately before Emacs asks for another key. It does
not send an answer.

All 44 now have exact matches. The full range produced **3,983 matches,
17 previously reviewed differences, zero unexpected differences and
zero missing recordings**. The 17 remain in the existing review ledger.

## Expanded campaign

The first run used the editor before the fixes below. The final replay
checked all 104,500 complete inputs against the saved GNU states after
fixing tab handling in paragraph fill. Every session that could invoke
`delete-blank-lines` also used its updated implementation.

The main run used seeds 2027000000–2027099999. The next 500 seeds,
2027100000–2027100499, brought the number of comparisons above 100,000
despite the timeouts. Both sets use `expanded`. No new exceptions were
added to the review ledger.

| Set | Initial matches | Initial differences | Replay matches | Replay differences | Missing |
|---|---:|---:|---:|---:|---:|
| Campaign | 92,108 | 7,836 | 94,763 | 5,181 | 56 |
| Reserve | 470 | 29 | 485 | 14 | 1 |
| Combined | 92,578 | 7,865 | 95,248 | 5,195 | 57 |

All 57 missing results were in HCL or Terraform. Each failed two
persistent worker attempts and a fresh 60-second Emacs run. A subsequent
isolated retry of every input also failed to produce a state. In
sampled backtraces, the installed HCL mode's `hcl-end-of-defun`
repeatedly examined nesting at end of buffer after edits left braces
unbalanced. Seed 2027004922 is one example. Interrupted diagnostic runs
were excluded.

## Where the differences occur

The table below covers the main 100,000 sessions. The language sample
used all 34 available modes. The [mode list](README.md#random-cases)
explains the other 32. Workflow cases save both files, so they detect
changes even when the user has switched away from the affected buffer.
Window cases compare the selected buffer and buffer list. Screen layout
and wrapping need the terminal oracle.

| Session type | Sessions | Initial differences | Replay differences | Missing |
|---|---:|---:|---:|---:|
| Languages | 35,145 | 7,010 | 5,155 | 56 |
| Minibuffer | 10,137 | 22 | 9 | 0 |
| Text | 19,668 | 32 | 7 | 0 |
| Workflows | 25,057 | 766 | 6 | 0 |
| Windows | 9,993 | 6 | 4 | 0 |

The language generator inherits the original exclusions of
`indent-region` in Python and Go and `fill-paragraph` in Go.
The following breakdown counts language sessions only.

| Emacs mode | Sessions | Initial differences | Replay differences | Missing |
|---|---:|---:|---:|---:|
| hcl-mode | 1,031 | 737 | 696 | 27 |
| terraform-mode | 1,012 | 690 | 608 | 29 |
| bazel-mode | 1,051 | 520 | 389 | 0 |
| protobuf-ts-mode | 1,033 | 465 | 374 | 0 |
| toml-ts-mode | 1,071 | 401 | 327 | 0 |
| sql-mode | 1,025 | 457 | 313 | 0 |
| diff-mode | 1,051 | 313 | 306 | 0 |
| markdown-ts-mode | 1,020 | 347 | 258 | 0 |
| makefile-gmake-mode | 1,004 | 464 | 252 | 0 |
| go-mod-ts-mode | 1,036 | 466 | 163 | 0 |
| yaml-ts-mode | 1,022 | 143 | 143 | 0 |
| dockerfile-ts-mode | 1,066 | 495 | 136 | 0 |
| go-work-ts-mode | 1,068 | 451 | 129 | 0 |
| elixir-ts-mode | 1,017 | 107 | 108 | 0 |
| tsx-ts-mode | 1,027 | 85 | 85 | 0 |
| php-ts-mode | 1,053 | 84 | 84 | 0 |
| ruby-ts-mode | 983 | 83 | 83 | 0 |
| heex-ts-mode | 1,015 | 81 | 81 | 0 |
| bash-ts-mode | 1,031 | 75 | 76 | 0 |
| go-ts-mode | 1,007 | 51 | 51 | 0 |
| csharp-ts-mode | 1,071 | 47 | 47 | 0 |
| c++-ts-mode | 1,048 | 47 | 47 | 0 |
| css-ts-mode | 1,021 | 43 | 43 | 0 |
| c-ts-mode | 1,095 | 42 | 42 | 0 |
| js-ts-mode | 1,004 | 42 | 42 | 0 |
| lua-ts-mode | 1,006 | 40 | 40 | 0 |
| python-ts-mode | 1,067 | 38 | 38 | 0 |
| html-ts-mode | 1,024 | 39 | 38 | 0 |
| mhtml-ts-mode | 1,025 | 33 | 33 | 0 |
| rust-ts-mode | 1,037 | 32 | 32 | 0 |
| cmake-ts-mode | 1,044 | 28 | 27 | 0 |
| java-ts-mode | 1,003 | 26 | 26 | 0 |
| typescript-ts-mode | 1,054 | 21 | 21 | 0 |
| json-ts-mode | 1,023 | 17 | 17 | 0 |

Of the 5,181 remaining differences, 4,099 involved buffer text,
3,519 involved point, 2,319 involved the mark, 922 involved the
kill ring and 710 involved an echo-area message. A session can change
more than one field. Comparing whole sessions, 2,667 previously
different cases now agree and 12 previously matching cases now differ.
Eleven of these differences reproduced on isolated runs.

An interim replay found 21 newly divergent sessions. Seven had a mark
one character early after inserting a rectangle into another file and
filling the paragraph. Preserving the marker after each tab as the tab
becomes a space fixed all seven, including 2027023689. Seed 2027090281
now matches after a separate correction to `delete-blank-lines`.
The regression cases include `fuzz-batch-fill-rectangle-mark` and
`fuzz-text-blank-first`.

Additional checks outside the campaign compared undo and redo after
these tab edits. Both match for the rectangle workflow. After filling
a tab following sentence punctuation, undo or redo can still differ in
point or mark. For example, append `C-/` to `fuzz-batch-fill-tab-mark`.

The syntax parser limits time spent on matching-parenthesis feedback.
The final replay omitted “Mismatched parentheses” in 2027088510.
Earlier runs under load also omitted it in 2026125091, 2027027917 or
2027075748. All four showed the message in isolated tests. The totals
retain the outcomes of the complete final pass.

## Fixes and remaining examples

Several high-frequency groups had the same cause. For example, four
different ways to visit a second file exposed rectangle insertion with
short, tabbed lines. The four largest groups alone accounted for 195
file-content differences. Focused cases under `cases/fuzz-batch-*`,
`cases/fuzz-text-*` and `cases/fuzz-language-*` cover changes including
rectangle padding, East Asian line breaks, sentence spacing and fill
undo, blank comment delimiters, list motion, defun selection, named
sibling transposition and the comment prefixes in TOML and Dockerfiles.
The blank delimiter panic appeared while reducing an input. No original
session in the main run panicked.

The first run produced 6,749 groups by mode, changed fields and reduced
keys, including missing results. One bug can produce many groups. The
following reductions still differed when replayed individually at
`0fcda27`.

| Seed | Mode and keys | Observed difference |
|---|---|---|
| 2027006569 | HCL `C-M-p` | Emacs signals “No previous group” inside a block. Noel moves to the buffer start. |
| 2027000808 | Terraform `RET` | Noel indents a continuation inside a quoted value by four extra spaces. |
| 2027040534 | Bazel `RET` | Splitting a quoted file name in `srcs` leaves point at column zero. Emacs inserts four spaces. |
| 2027000252 | Protobuf `M-j` | Noel adds two spaces when splitting a top-level declaration. |
| 2027002180 | SQL `C-M-a` | Emacs stops at the statement. Noel moves before the leading comment and sets a mark. |
| 2027002469 | Make `TAB` | Emacs inserts a tab inside a comment. Noel leaves the line unchanged. |
| 2027002519 | Markdown `C-M-h` | Emacs marks a heading. Noel leaves the region inactive. |
| 2027014729 | TSX `M-;` | Emacs uses a JSX comment in markup. Noel uses a line comment. |

## Language-mode follow-up

Compared with `0fcda27`, **2,424 previously different sessions now
match**, including the 12 regressions from the first campaign. Every
previous match still agrees. No review exceptions were added. The
original 4,000 still have 3,983 matches and the same 17 reviewed
differences.

| Expanded set | Matches | Differences before | Differences now | Missing |
|---|---:|---:|---:|---:|
| Campaign | 97,179 | 5,181 | 2,765 | 56 |
| Reserve | 493 | 14 | 6 | 1 |
| Combined | 97,672 | 5,195 | 2,771 | 57 |

All 104,500 inputs ran again against the recorded Emacs states. The
last change affected only HCL and Terraform region indentation.
All 2,053 sessions in those modes then ran again. Their results
replace the corresponding rows above, after matching the seed,
complete input and Emacs recording. Four more sessions matched.
The merged reports are in `target/fidelity/merged`.

The following counts include the reserve. The first four modes
accounted for 2,072 differences and now account for 66. The same
57 incomplete HCL and Terraform recordings remain missing. Noel stops
at the accessible buffer limit when a block has no closing brace.
A [Rust test](../../crates/noel-syntax/src/structure/hcl.rs) checks
that behavior because the pinned Emacs can loop on this input.

| Mode | Inputs | Differences before | Differences now | Missing |
|---|---:|---:|---:|---:|
| HCL | 1,032 | 696 | 29 | 28 |
| Terraform | 1,021 | 612 | 17 | 29 |
| Bazel | 1,054 | 390 | 11 | 0 |
| Protobuf | 1,036 | 374 | 9 | 0 |
| Diff | 1,054 | 307 | 64 | 0 |
| Make | 1,010 | 252 | 123 | 0 |
| go.work | 1,070 | 129 | 99 | 0 |
| Markdown | 1,024 | 259 | 256 | 0 |
| SQL | 1,030 | 313 | 312 | 0 |
| TOML | 1,074 | 327 | 327 | 0 |

TOML, SQL and Markdown now account for the three largest groups.
Remaining issues include SQL statement motion, marking Markdown
headings, navigating damaged declarations and editing inside Diff
prompts. A single session can expose several of these behaviors.

### Behavior covered

The 93 new `fuzz-fidelity-*` cases include the fixes below. The HCL,
Terraform, Bazel, Protobuf and Make [examples](#fixes-and-remaining-examples)
now match both as reductions and as complete sessions.

- In HCL and Terraform, block navigation, marking and filling account
  for the position of the opening brace. Indentation accounts for
  strings split by a newline and the effect of replacing whitespace on
  point and mark.
- Bazel uses relative indentation, including on a line split inside
  a string. Protobuf indents body members and closing tokens and
  recognizes messages, enums, services and RPCs as defuns. These are
  interactive rules. Standalone formatting conventions remain available.
- Diff commands move between file headers, mark a file's patch and
  handle movement into a read-only minibuffer prompt. `M-{` and `M-}`
  move by file. In a read-only diff the same keys work without Meta.
- Makefile filling preserves targets and recipe boundaries and wraps
  variable assignments. `TAB` works inside comments. Further cases
  cover expression transposition in Markdown, go.work and Protobuf,
  and reindenting a shell function with a missing closing brace.
- Replaying all modes exposed a Dockerfile regression in 2027032494.
  When marking an unfinished expression, the error can leave point
  before the leading comment. The next deletion now removes the
  intended character.

### Fresh inputs

Another 1,000 sessions used the `languages` profile with one mode per
run. Each recording was replayed with both the previous build and the
updated editor. Two Terraform regressions found here concerned undo
after a region `TAB` and a spurious modification on an empty region.
After fixing them, no previous match regressed.

| Mode | First seed | Inputs | Matches before | Matches now | Differences now | Missing |
|---|---:|---:|---:|---:|---:|---:|
| `bazel-mode` | 2027200000 | 250 | 174 | 246 | 4 | 0 |
| `protobuf-ts-mode` | 2027200250 | 250 | 159 | 247 | 3 | 0 |
| `hcl-mode` | 2027200500 | 250 | 87 | 237 | 9 | 4 |
| `terraform-mode` | 2027200750 | 250 | 91 | 239 | 5 | 6 |
| Combined | | 1,000 | 511 | 969 | 21 | 10 |

The `all` profile also matched 699 of 700 new inputs beginning at
2026128000. Both builds differed on Ruby seed 2026128672. After
`C-M-h .` the oracle indents the leading dot eight columns further.
The headless fuzzer ran 2,350 sessions of 150 steps each beginning
at 2026129000 without a panic or hang.

### Intermittent delimiter messages

The four timing-sensitive seeds above ran 250 times each with ten
workers sharing one logical CPU. Before the change, 25 of 1,000 runs
lost the mismatch warning. All 1,000 matched afterward. On Linux and
macOS, parsing a prefix of at most 4 KiB now charges the editor
thread's CPU time. Longer prefixes keep the elapsed-time budget.
The [structure tests](../../crates/noel-syntax/tests/structure_cases.rs)
simulate a scheduling pause and also check that quit stops the search.

## Reproduction

The [run instructions](README.md#campaigns-and-replay) describe the
per-seed JSON Lines recordings, TSV reports and offline replay. The
recordings live under `target/fuzz-work/{ordinary,campaign,reserve}`
in the campaign workspace. The merged replay reports are in
`target/fuzz-work/latest`. Build artifacts are ignored by Git. These
commands regenerate inputs from the seed ranges, using a separate output
directory to preserve any saved snapshots.

```sh
export NOEL_FUZZ_OUT="$PWD/target/fuzz-work/repeat"
NOEL_FUZZ_PROFILE=all just oracle-fuzz 4000 2026122000
NOEL_FUZZ_PROFILE=expanded just oracle-fuzz 100000 2027000000
NOEL_FUZZ_PROFILE=expanded just oracle-fuzz 500 2027100000
NOEL_FUZZ_PROFILE=expanded just oracle-fuzz 1 2027000252
NOEL_FUZZ_PROFILE=languages NOEL_FUZZ_MODE=bazel-mode NOEL_FUZZ_REDUCE=0 \
    just oracle-fuzz 250 2027200000
```

Runs with remaining differences or missing recordings exit unsuccessfully.
A fresh run on a later build may give different outcomes or reductions.
