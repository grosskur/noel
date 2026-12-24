# Batch compatibility campaign, December 2026

The pinned GNU Emacs (`2f9a4fdea39a`) returned **100,443 recordings**
from 100,500 consecutive new sessions. Another 4,000 sessions replayed
the original review range. All inputs and both available results were
retained per seed. A missing result is a failed check. A reviewed
difference is counted separately and requires the exact input, recorded
state and previously accepted field changes.

Seventeen rounds replayed the same inputs. The [first](#language-mode-follow-up)
focused on HCL, Terraform, Bazel, Protobuf and Diff. The
[second](#toml-sql-and-markdown) focused on TOML, SQL and Markdown.
The [third](#gomod-yaml-and-dockerfile) covered go.mod, YAML and Dockerfile
and the [fourth](#gnu-make-elixir-and-gowork) covered GNU Make, Elixir
and go.work. The [fifth](#tsx-php-and-ruby) covered TSX, PHP and Ruby.
The [sixth](#heex-bash-and-sql) covered HEEx, Bash and SQL.
The [seventh](#diff-go-and-c) covered Diff, Go and C++.
The [eighth](#c-javascript-and-c) covered C#, JavaScript and C.
The [ninth](#lua-css-and-html) covered Lua, CSS and HTML.
The [tenth](#python-rust-and-mhtml) covered Python, Rust and MHTML.
The [eleventh](#bash-hcl-and-cmake) covered Bash, HCL and CMake.
The [twelfth](#java-typescript-and-ruby) covered Java, TypeScript and Ruby.
The [thirteenth](#json-text-and-elixir) covered JSON, text and Elixir.
The [fourteenth](#mhtml-go-and-bazel) covered MHTML, Go and Bazel.
The [fifteenth](#protobuf-markdown-and-javascript) covered Protobuf,
Markdown and JavaScript.
The [sixteenth](#bash-editing) covered Bash editing.
The [seventeenth](#html-and-hcl) covers HTML editing and the HCL
and Terraform timeouts.
The initial campaign results below are preserved for comparison.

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
zero missing recordings**. The ledger held those 17 at the time of the original run.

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

TOML, SQL and Markdown accounted for the three largest groups at
this point. Issues included SQL statement motion, marking Markdown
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

## TOML, SQL and Markdown

Compared with `b1ebe04`, **824 more sessions in these three modes
match**. Both original examples, SQL seed 2027002180 and Markdown
seed 2027002519, now match in full. The replay kept all the original
GNU snapshots and the same review ledger.

| Mode | Inputs | Differences before | Differences now | Missing |
|---|---:|---:|---:|---:|
| TOML | 1,074 | 327 | 0 | 0 |
| SQL | 1,030 | 312 | 66 | 0 |
| Markdown | 1,024 | 256 | 5 | 0 |
| Combined | 3,128 | 895 | 71 | 0 |

All 104,500 saved inputs ran again. Comparing the outcome of each
seed with the previous replay found **827 new matches and no
regressions**. The additional three matches were C# 2027009344,
YAML 2027057715 and Text 2027070151. The original 4,000 retained
3,983 matches and the same 17 reviewed differences. The 57 missing
recordings in the expanded set are still all in HCL and Terraform.

| Expanded set | Matches | Differences before | Differences now | Missing |
|---|---:|---:|---:|---:|
| Campaign | 98,005 | 2,765 | 1,939 | 56 |
| Reserve | 494 | 6 | 5 | 1 |
| Combined | 98,499 | 2,771 | 1,944 | 57 |

The largest remaining groups are go.mod (161), YAML (142) and
Dockerfile (134). The reports for this pass are in
`target/modes-work/final` in the campaign workspace.

### Changes covered by the recordings

The 86 new `fuzz-modes-*` cases exercise the following behavior.

- TOML distinguishes table headers from arrays and inline tables.
  Quotes and comments affect expression motion, including while typing
  a broken value. Interactive indentation leaves key lines alone.
  Undo covers comment removal and repeated paragraph filling.
  Two obsolete TOML comment allowances were removed from the
  [structure tests](../../crates/noel-syntax/tests/structure.rs).
- SQL remaps the commands on `C-M-a` and `C-M-e` to statement motion.
  A configured shortcut for either original command works the same
  way. The cases include quoted semicolons, incomplete statements,
  edits after a search, counts in both directions and an exact start
  where the reference reports a nesting error. Noel detects the
  repeated search without recursing.
- Markdown uses default expression and defun scans for movement
  and marking. For `C-M-t` it searches embedded HTML, fenced code,
  inline syntax and block nodes as applicable. The cases also cover
  comment continuation, region indentation and editing folded text.
  The transposition checks included separate probes at 516 positions
  across eight sample buffers. All matched.

### Independent inputs

The `languages` profile generated another 500 sessions per mode.
Both builds ran against the same fresh recordings. No previous match
regressed.

| Mode | First seed | Matches before | Matches now | Differences now | Missing |
|---|---:|---:|---:|---:|---:|
| `toml-ts-mode` | 2027300000 | 364 | 500 | 0 | 0 |
| `sql-mode` | 2027300500 | 346 | 461 | 39 | 0 |
| `markdown-ts-mode` | 2027301000 | 369 | 499 | 1 | 0 |
| Combined | | 1,079 | 1,460 | 40 | 0 |

Across the two sets, 507 SQL sessions used `C-M-a` or `C-M-e`.
When a search fails, Emacs can reuse a match from another operation,
including parsing the test's key sequence. In a separate diagnostic
run, clearing match data immediately after the harness parsed those
keys changed 51 GNU outcomes. All 51 then matched. The other 54 SQL
differences persisted. Noel retains the previous SQL match across
edits. It does not share all the search state of unrelated commands.
The tables count all 105 differences.

Five Markdown sessions ended with point inside a fold. The harness
records point in a post-command hook, before Emacs adjusts it for
invisible text. Appending `C-x =` to each session produced matching
states (2027014013, 2027023197, 2027035197, 2027054964 and 2027301217).
Seed 2027040773 expanded a name from the temporary test path.
The original six differences remain counted. Additional probes
outside these sessions found differences in Rust fence indentation,
malformed multiline TOML inline tables and redo after whitespace edits.

The `all` profile matched 494 of 500 new inputs beginning at
2027312000. The same six inputs differed on both builds. They were
HTML 2027312095, HEEx 2027312230, C++ 2027312285 and Bash 2027312097,
2027312317 and 2027312402. The headless fuzzer completed 2,000
sessions of 150 steps beginning at 2027310000 without a panic or
hang. It used `C-g` to end 66 sessions.

A further 500 sessions in narrowed buffers found a marker leak
in Vue seed 2027313036. The embedded CSS parser could see a closing
brace beyond the accessible end. Filling now leaves that partial
block alone and releases both markers on an editing error. All 500
sessions passed on rerun. The [headless tests](../../crates/noel-core/tests/web.rs)
also cover a read-only block.

## go.mod, YAML and Dockerfile

Compared with `bc022f2`, **450 more saved sessions matched, with no
regressions** across 104,500 inputs. These three modes account for
437 of the new matches. The other 13 came from Bash, C, C#, CSS, HCL,
HTML, JavaScript, Lua and TSX. The 4,000 original inputs retained
3,983 matches and the same 17 reviewed differences.

| Expanded set | Matches | Differences before | Differences now | Missing |
|---|---:|---:|---:|---:|
| Campaign | 98,454 | 1,939 | 1,490 | 56 |
| Reserve | 495 | 5 | 4 | 1 |
| Combined | 98,949 | 1,944 | 1,494 | 57 |

All 57 missing GNU results are in HCL and Terraform. The largest
remaining groups of differences are GNU Make (123), Elixir (107)
and go.work (99). Of these 329 differences, 286 involve the actual
buffer text. Good starting points for reduction are `C-M-\` in Make
(47 differing sessions included it), `M-q` in Elixir (61) and `M-;`
in go.work (50). A key appearing in a session does not establish
which command caused the first difference. The 1,500 additional
TOML, SQL and Markdown sessions retained the same outcomes.

### Targeted checks

Each mode ran 500 additional sessions using its original `languages`
fixture and 500 using the new `config` profile. Each column of
differences below counts failures on the earlier build. **All 6,141
inputs now match**, with no missing recordings or exceptions.

| Mode | Saved inputs | Saved differences | Fresh `languages` differences | Fresh `config` differences |
|---|---:|---:|---:|---:|
| go.mod | 1,040 | 161 | 75 | 96 |
| YAML | 1,029 | 142 | 73 | 48 |
| Dockerfile | 1,072 | 134 | 51 | 112 |
| Combined | 3,141 | 437 | 199 | 256 |

A further 500 `config` sessions mixed all three modes. They went from
411 to 500 matches, bringing the total to **6,641 of 6,641**. The
last two failures, 2027424230 and 2027424379, both reduced to `M-h`
in a Go module file with a line containing only `//`. Like Go,
`go.mod` treats such a line as a paragraph separator.

- **go.mod** checks indentation in unfinished directives, motion
  through quoted paths, transposition and filling of `//` comments.
  The additional files include an indirect dependency, a replacement
  block and an incomplete requirement block.
- **YAML** checks mapping navigation, scans through comments, quoted
  scalars and filling inside a block scalar. The additional files use
  flow collections, anchors, a merge key and multiline values. The
  `indent-yaml-region` exception and the YAML structure exceptions
  were removed after their cases matched.
- **Dockerfile** checks instruction boundaries, continuation alignment,
  comments and filling. The additional files use a continued shell
  command, a JSON command, build stages, expansions and a heredoc.

Region undo used to select individual edits inside a combined comment
change. It now checks the whole affected range and keeps the point
record with the edit on undo and redo. A separate 648-case check varied
the mode, indentation, comment status, command, selection and undo
sequence. It went from 424 differences to none.

The new batch fixtures include a separate deliberate difference.
In [this case](cases/fuzz-config-undo-shift-only.case) Emacs clears
the modified flag even though a subsequent insertion outside the
region remains. Noel still prompts to save. The [exit test](../../crates/noel-core/tests/save_questions.rs)
checks that the insertion reaches disk after saving. This exception
does not apply to any random session.

The default profile matched 494 of 500 new inputs beginning at
2027423000. The same six differed before and after this pass.
They were Python 2027423051, Ruby 2027423195, C 2027423323,
CSS 2027423327, Go 2027423366 and HEEx 2027423452.
The replay reports are under `target/config-work/verify` and
`target/config-work/para` in the campaign workspace.

### Headless and redisplay checks

Headless seed 2027421311 entered Markdown view after narrowing a
Svelte buffer. Inserting a missing newline beyond the accessible
end caused a panic. The [reduced case](cases/narrow-markdown-view.case)
checks where the newline goes and how the restriction changes.
All 2,000 sessions of 150 steps passed on rerun, with 100 stopped
by `C-g`. All 500 additional narrowed sessions completed without
a panic, hang or `C-g`.

An intermittent [redisplay check](../../crates/noel-core/tests/redisplay.rs)
found a change in cursor position when rebuilding the Markdown markup
cache. Pausing the test process for 73 ms at a time reproduced a
disagreement between cached and fresh frames in four of four runs.
The parser could remember a short line as too slow to display. On
Linux and macOS short embedded parses now use the thread's CPU time
within the 50 ms budget. All four runs with the same pauses passed.

## GNU Make, Elixir and go.work

Across the original 104,500 inputs, 326 more sessions matched than
at `8aa9773`. No previous match regressed. The three target modes
accounted for 316 of those changes, HEEx for six and Python for four.
The original 4,000 retained 3,983 matches and the same 17 reviewed
differences.

| Expanded set | Matches | Differences before | Differences now | Missing |
|---|---:|---:|---:|---:|
| Campaign | 98,780 | 1,490 | 1,164 | 56 |
| Reserve | 495 | 4 | 4 | 1 |
| Combined | 99,275 | 1,494 | 1,168 | 57 |

The missing results are unchanged in HCL and Terraform. The largest
remaining groups are TSX (85), PHP (84) and Ruby (83). Starting points
for reduction include `M-;` in TSX (41 sessions), `RET` in PHP (45)
and `M-q` in Ruby (31). The counts indicate which sessions used a
command. The first difference may occur elsewhere in the sequence.

All 3,500 additional go.mod, YAML and Dockerfile inputs still match.
The 1,500 additional TOML, SQL and Markdown inputs retained the same
1,460 matches and 40 differences. The replay reports are under
`target/lang-work/{wide,verify,stage6}` in the campaign workspace.

### Targeted checks

The starting build at `8aa9773` reproduced all 329 differences in the
three modes. Two fresh sets of 500 sessions per mode found another
355. The `languages` set used the original documents. The `varied` set
used three other starting documents per mode. All 6,102 inputs had
GNU Emacs recordings. **6,085 matched** after this pass, up from 5,418.
No previous match in these sets regressed.

This pass added 130 batch cases recorded by the pinned GNU Emacs.
They cover the three modes, undo after `M-z` and a narrowed buffer.
The [command inventory](../../docs/command-coverage.md) still has
554 names.

| Mode | Saved inputs | Saved differences before | Fresh `languages` differences before | Fresh `varied` differences before | Remaining across all three sets |
|---|---:|---:|---:|---:|---:|
| GNU Make | 1,010 | 123 | 54 | 91 | 0 |
| Elixir | 1,022 | 107 | 39 | 62 | 17 |
| go.work | 1,070 | 99 | 44 | 65 | 0 |
| Combined | 3,102 | 329 | 137 | 218 | 17 |

- **GNU Make** covered conditionals, pattern rules and continued
  assignments. `TAB` inserts a tab. A hash inside a symbol can travel
  with the word. [Filling continued prerequisites](cases/fuzz-lang-make-fill-rule.case)
  works even when the parser has no assignment node. Another 16,254
  combinations of commands and starting positions matched Emacs.
- **Elixir** covered pipelines, case clauses and documentation strings.
  The [comment motion case](cases/fuzz-lang-elixir-up-comment.case)
  checks that `C-M-u` finds the enclosing block even with parentheses
  in the comment. The [heredoc case](cases/fuzz-lang-elixir-closing-newline.case)
  checks that splitting the closing line preserves its margin.
- **go.work** covered quoted module paths, replacements and unfinished
  blocks. [Continuing a comment](cases/fuzz-lang-gowork-comment-quoted-path.case)
  checks where `M-j` puts the comment marker before a quoted path.
  A [reduced undo case](cases/fuzz-lang-undo-zap-boundary.case)
  also caught the effect of answering the `M-z` prompt on the next undo
  boundary.

### String contents

At the time, all 17 remaining disagreements involved the
[literal preservation rule](cases/indent-elixir-string.case). Splitting
an ordinary string in Emacs can introduce spaces into its value. Noel
then kept the original whitespace. The affected saved seeds are
2027000580, 2027004754, 2027023058, 2027024596, 2027053827,
2027058559, 2027063015, 2027066199, 2027070676, 2027072124,
2027083283, 2027091142 and 2027094248. The fresh `languages` seeds
are 2027500633, 2027500756 and 2027500825.

In `varied` seed 2027510924, after removing the surrounding module,
Emacs moves the closing triple quotes to column zero during region
indentation. The string gains two leading spaces. Noel then kept
the two-space margin. All 17 counted as differences until the
[thirteenth replay](#json-text-and-elixir).

### General and narrowed editing

The default profile matched 493 of 500 new inputs beginning at
2027523000. The same seven differed at `8aa9773` and after this pass.
They were text mode 2027523007 and 2027523490, HTML 2027523045, Ruby
2027523165 and 2027523477, CSS 2027523371 and Go 2027523494.

The headless fuzzer ran 2,000 sessions of 150 steps without a panic
or hang. It used `C-g` to end 266 sessions. In the separate narrowed
run, seed 2027522301 found a hang in Elixir. A forward list scan
could reach a hash in the hidden part of a string, jump back to
the end of the visible part and visit the same hash indefinitely.
The [reduced case](cases/narrow-elixir-string.case) checks `C-M-n` at
the end of a single accessible character. The scanner now uses the
end of the syntax unit as its limit. The reproducer finished without
`C-g` and all 500 narrowed sessions passed on rerun, 13 with `C-g`.

## TSX, PHP and Ruby

Across the 104,500 saved sessions, **235 more matched** than at
`b18305b`. The three target modes gained 232 matches and HTML gained
three. No previous match regressed. The original 4,000 retained 3,983
matches and the same 17 reviewed differences.

| Expanded set | Matches | Differences before | Differences now | Missing |
|---|---:|---:|---:|---:|
| Campaign | 99,014 | 1,164 | 930 | 56 |
| Reserve | 496 | 4 | 3 | 1 |
| Combined | 99,510 | 1,168 | 933 | 57 |

The 57 missing recordings are still in HCL and Terraform. The largest
remaining groups are HEEx (75), Bash (74) and SQL (66). Of these,
36 HEEx and 45 Bash sessions included `RET`. In SQL, 43 included
`C-M-a`. The first difference may occur elsewhere in the sequence.

### Targeted checks

The starting build at `b18305b` reproduced all 252 differences in the
three modes. Two more sets of 500 sessions per mode found another 395.
All 6,077 inputs had GNU Emacs recordings. The `languages` profile used
the original files. The filtered `varied` profile used three new files
per mode, including nested JSX, HTML around PHP, and Ruby heredocs.
The number of matches rose from 5,430 to **6,040**.

| Mode | Saved inputs | Saved differences before → after | Fresh `languages` differences before → after | Fresh `varied` differences before → after |
|---|---:|---:|---:|---:|
| TSX | 1,034 | 85 → 0 | 43 → 0 | 98 → 0 |
| PHP | 1,055 | 84 → 0 | 45 → 0 | 92 → 0 |
| Ruby | 988 | 83 → 20 | 44 → 12 | 73 → 5 |

This pass added 163 batch cases and one terminal case. Another
8,652 probes ran twelve commands at every character boundary in
eight files. They include motion across expressions and lists,
entering and leaving lists,
sentence movement, transposition, and locating or marking a definition.
All 4,260 TSX and 4,392 PHP probes matched.

- In TSX, movement treats each tag's angle brackets as a pair and
  the whole element as a list. The cases cover transposition across
  a tag, indentation after a split attribute, and the choice between
  JSX and TypeScript comment syntax.
- In PHP, the cases cover splitting calls, arrays and declarations,
  editing across a PHP tag, undo after removing an HTML comment,
  and using the PHPDoc grammar to transpose a complete description.
  Sentence counting uses the embedded markup as well as the host tree.
- Ruby cases cover method arguments, blocks, interpolation, heredoc
  boundaries, and paragraph movement across lines containing spaces.
- Two sessions exposed how external tree-sitter scanners classify
  non-ASCII letters. Both [a tag in PHP](cases/fuzz-web-php-unicode-tag.case)
  (2027600960) and [a Ruby heredoc](cases/fuzz-web-ruby-unicode-heredoc.case)
  (2027611178) matched when running the same executable with UTF-8
  character classification. Parsing now selects UTF-8 on the calling
  thread and restores its previous locale afterwards. This also
  resolved three `mhtml-ts-mode` sessions (2027014924, 2027024733
  and 2027071450). All three still differed immediately before
  the scanner change.
- In plain ASCII with a line ending, `C-x =` omits file encoding details
  for a newly typed non-ASCII character until it is saved. An initial
  replay caught a regression on an empty file (2027057811). Empty files
  and files without line endings use UTF-8 from the start. The
  [terminal case](../oracle-tty/cases/modeline-no-eol-80x24.case)
  checks the corresponding mode line.

### Remaining differences

All 37 counted as differences in this round. In 32 Ruby sessions
`M-q` preserved line breaks in code where GNU Emacs joined the lines.
The [twelfth replay](#java-typescript-and-ruby) resolved all 37.
Four more Ruby sessions involved comments or filling around
interpolation (2027006376, 2027033527, 2027079038 and 2027084443).
The last involved commenting in a malformed heredoc (2027611087).

PHP session 2027600980 differed once during an earlier replay under
load. It matched on three individual reruns, a repeat of the entire
1,500-session `languages` set and the final replay.
Four C++ sessions also varied across earlier runs under load
(2027027152, 2027087123, 2027623021 and 2027623076). All four
matched on individual replays at `b18305b`, immediately before the
scanner change and on the final build.

### Other modes and headless tests

The 3,000 additional GNU Make, Elixir and go.work sessions retained
2,996 matches. All 3,500 go.mod, YAML and Dockerfile sessions still
matched. The 1,500 TOML, SQL and Markdown sessions retained 1,460
matches. The replay reports are under `target/web-work/utf` in
the campaign workspace.

The default oracle fuzzer matched 495 of 500 fresh sessions. The same
five differences reproduced at `b18305b` in C (2027623080), C++
(2027623096), Bash (2027623237), JavaScript (2027623289) and C#
(2027623447).

Nine headless sessions timed out during a system stall. On rerun all
2,000 sessions of 150 steps finished without a panic or hang, 89 with
`C-g`. All 500 narrowed sessions finished without `C-g`. After the
scanner change, the final 500 regular sessions (including all nine
timeouts) and all 500 narrowed sessions passed again, 44 and four
respectively with `C-g`.

## HEEx, Bash and SQL

The replay found **157 more matches** than at `bcace73` across 104,500
saved sessions. All 75 HEEx differences closed. Bash gained 46 matches
and SQL gained 36. The original 4,000 retained 3,983 exact matches and
the same 17 reviewed differences. No previous match regressed.

| Expanded set | Matches | Differences before | Differences now | Missing |
|---|---:|---:|---:|---:|
| Campaign | 99,171 | 930 | 773 | 56 |
| Reserve | 496 | 3 | 3 | 1 |
| Combined | 99,667 | 933 | 776 | 57 |

The 57 missing recordings are still in HCL and Terraform. The largest
remaining groups are Diff (64), Go (51) and C++ (47). Of the Diff
sessions, 38 included `C-x C-;`. In Go, 41 included `RET`, as did 25
in C++. A later command can expose a difference from an earlier step.

The wide replay ran while the last HEEx and Bash fixes were in progress.
The final build repeated all 3,084 targeted sessions as well as the
original and reserve sets. Replacing those rows by seed changed three
HEEx results to matches. The combined tables are under
`target/shell-work/combined` in the campaign workspace.

### Targeted checks

The starting build reproduced all 215 differences in the three modes.
Two new sets of 500 sessions per mode found 344 more. The `languages`
profile used the original files. The filtered `varied` profile added
nine documents, including a loop split across HEEx directives, a Bash
heredoc and SQL statements containing quoted semicolons. All 6,084
inputs had GNU recordings. Matches rose from 5,525 to **5,961**.

| Mode | Saved inputs | Saved differences before → after | Fresh `languages` differences before → after | Fresh `varied` differences before → after |
|---|---:|---:|---:|---:|
| HEEx | 1,019 | 75 → 0 | 38 → 0 | 86 → 0 |
| Bash | 1,035 | 74 → 28 | 38 → 18 | 107 → 25 |
| SQL | 1,030 | 66 → 30 | 20 → 10 | 55 → 12 |

This pass added 178 batch cases. The original unfiltered seed streams
are unchanged. A separate sweep ran twelve commands at every character
boundary in four HEEx and four Bash documents. The commands move over,
into or out of expressions and lists, transpose expressions, navigate
sentences, and move to or mark a definition. All 3,396 HEEx and 3,372
Bash checks matched. The Bash structure tests now include both positions
between the dollar sign and the opening bracket of an expansion.

- HEEx uses the same Elixir tree for the opening and closing directives
  of a block. Motion and indentation can follow the block across HTML.
  A template comment above an element stays out of `C-M-h`'s selection.
  `M-;` uses HTML comments even in an expression. Paragraph filling
  preserves tag boundaries, and undo restores the original line breaks.
- Bash distinguishes single-quoted patterns from interpolated strings,
  keeps special parameters together and recognizes a hash attached to
  a word. Motion treats the newlines around the heredoc body and its
  end marker as string delimiters. Indentation also follows command
  continuations, case patterns and incomplete blocks.
- SQL tracks the previous search by character position, so an edit
  before that match leaves the saved offsets in place. Statement
  motion can consult matches from common editing commands in the same
  buffer. Filling handles quoted values and block comments. Additional
  probes at 270 positions in block comments all matched.

### Remaining differences

Of the 71 Bash differences, 68 involve the resulting text. Common
examples include splitting a test, reindenting a damaged `if` body
and continuing a comment after an unmatched quote. The sweep above
used intact starting documents. Additional exploratory probes around
malformed syntax still found differences.

The 52 SQL differences have the same cause as 21 differences on the
earlier 500 SQL inputs starting at 2027300500. Across the four sets,
812 sessions used `C-M-a` or `C-M-e`. When a statement search fails,
GNU Emacs can reuse match data from parsing the test's key sequence.
In a diagnostic run covering all 812, clearing match data immediately
after key parsing changed precisely those 73 results. All 73 then
matched Noel. In a real terminal, earlier searches can also influence
the result. Noel models a subset of them. The tables retain the
original GNU results and count every difference.

### Other checks

The general fuzzer matched 495 of 500 fresh sessions. The five
differences also occurred at `bcace73` in Elixir (2027723156), C++
(2027723168 and 2027723178) and Python (2027723246 and 2027723468).
Two HEEx differences in that range now match.

The earlier 1,500 TOML, SQL and Markdown inputs gained 18 SQL matches,
bringing their total to 1,478. The 3,500 go.mod, YAML and Dockerfile
inputs all still matched. The 3,000 GNU Make, Elixir and go.work inputs
retained 2,996 matches. The 3,000 TSX, PHP and Ruby inputs retained 2,983.

All 2,000 headless sessions of 150 steps finished without a panic or
hang. Of these, 365 needed `C-g`. All 500 narrowed sessions finished,
10 with `C-g`. After the final changes, the last 500 regular sessions
passed again, 80 with `C-g`.

## Diff, Go and C++

Replaying the same 104,500 sessions as at `53e7da0` gained **158 exact
matches**. No previous match regressed. Of these gains, 152 were in
the three target modes and four more came from text-mode prompts.
The other two were previously reviewed results in the original 4,000
seeds. Both now agree with GNU Emacs, bringing that set to 3,985
matches and 15 reviewed differences.

| Expanded set | Matches | Differences before | Differences now | Missing |
|---|---:|---:|---:|---:|
| Campaign | 99,327 | 773 | 617 | 56 |
| Reserve | 496 | 3 | 3 | 1 |
| Combined | 99,823 | 776 | 620 | 57 |

The 57 missing recordings are in HCL and Terraform. C# (46) and
JavaScript (41) have the most remaining differences, followed by
C, CSS and Lua (40 each).

### Editing and movement

Each mode added 500 `languages` sessions on the original document and
500 filtered `varied` sessions on three new documents. The new inputs
include a patch creating a file, multiple hunks, a Go method, a switch,
a composite literal, a C++ template, a lambda and a struct. The old-file
header in a unified diff starts with the case format's `--- ` delimiter.
An inactive `<mark>` before that header preserves the patch text at
every starting position. The unfiltered seed stream is unchanged.

| Mode | Saved inputs | Saved differences before → after | Fresh `languages` differences before → after | Fresh `varied` differences before → after |
|---|---:|---:|---:|---:|
| Diff | 1,054 | 64 → 0 | 36 → 0 | 40 → 0 |
| Go | 1,008 | 51 → 10 | 22 → 6 | 39 → 8 |
| C++ | 1,050 | 47 → 0 | 22 → 0 | 18 → 0 |

Together the three modes matched **6,088 of 6,112** sessions, up from
5,773. The comparison replayed the exact new inputs against the old
binary as well as the updated editor. The wide replay ran before the
last fixes to custom comment delimiters and Go rune motion. Repeating
the 3,112 saved target sessions after those changes gave identical
results. The combined reports are under `target/native-work/combined`.

- In Diff, `M-;` and `C-x C-;` can ask for a comment starter. Many
  sequences kept editing inside that prompt. Motion and selection can
  reach into the read-only prompt, and an attempted kill can copy the
  selected text without deleting it. Patch navigation also handles
  metadata in mixed case and brackets split across hunk boundaries.
- Go and C++ use the recovered syntax tree during interactive
  indentation. This matters after splitting a keyword or leaving a call
  unfinished. The standalone formatter keeps its existing rules.
  C++ filling also preserves the undo position around comment padding.
- In Go, 17 differences follow the documented gofmt choices. Seven
  involve brackets in a backquoted string. The pinned mode treats
  those brackets as code, while Noel keeps them inside the string
  ([design §§15.5–15.6](../../docs/design.md)). All 24 count against
  the result. No exceptions were added.

A separate run tried twelve commands at every character boundary in
all twelve documents. They move by sexp, list, sentence and defun,
transpose sexps and mark a defun. All 4,296 Diff and 4,764 C++ checks
matched. Of 5,004 Go checks, 4,973 matched. The 31 differences were
all in the raw-string example. Further probes matched 1,720 checks
on Go rune literals and 2,320 on comment syntax in Go and C++.

There are 116 new paired cases under `tests/oracle/cases/fuzz-native-*`.
Three existing Go and three existing C++ cases now agree with their
original recordings and have left the exception lists. The full batch
suite now has 3,638 matches and 55 reviewed differences.

Two limits surfaced outside the session counts. In an editable Diff
buffer GNU Emacs binds `M-k` to `diff-hunk-kill`, while Noel still uses
`kill-sentence`. In C++, filling a line comment after a block comment
can also reformat code between them in Emacs. Noel preserves the code.

### Other modes and headless tests

The 500 `all` sessions starting at 2027823000 matched in 497 cases on
both builds. The same three differed in JavaScript (2027823111),
HTML (2027823322) and C (2027823424). C++ seed 2027801321 varied once
under load, then matched on 32 individual repeats and the full rerun.

The 14,000 additional sessions from the previous five rounds retained
1,478 matches for TOML, SQL and Markdown, 3,500 for go.mod, YAML and
Dockerfile, 2,996 for Make, Elixir and go.work, 2,983 for TSX, PHP and
Ruby and 2,935 for HEEx, Bash and SQL.

The first headless run exposed a hang in session 2027821171. Repeated
edits left an 82 KB Dart buffer with a long malformed line. Imenu
waited for the parse without checking for quit. The isolated session
now ends at the first `C-g`. A regression test also checks that the
cancelled lookup leaves no cached index and a later lookup succeeds.
All 2,000 sessions of 150 steps completed on the rerun, 226 with
`C-g`. All 500 narrowed sessions also completed, none needing `C-g`.

## C#, JavaScript and C

Across the 104,500 saved sessions, **130 more matched** the pinned GNU
Emacs than at `0360198`. All previous matches held. The three target
modes accounted for 123 gains in the expanded set. A shared change
also resolved an MHTML difference. In the original 4,000 sessions,
four C# and two JavaScript results moved from reviewed to matching.
That leaves 3,991 matches and nine reviewed differences in that set.

| Expanded set | Matches | Differences before | Differences now | Missing |
|---|---:|---:|---:|---:|
| Campaign | 99,449 | 617 | 495 | 56 |
| Reserve | 498 | 3 | 1 | 1 |
| Combined | 99,947 | 620 | 496 | 57 |

The missing recordings remain in HCL and Terraform. The largest
remaining groups are Lua (40), CSS (40) and HTML (37).

### Editing and movement

Each mode added 500 `languages` sessions and 500 filtered `varied`
sessions. The nine new documents exercise C# properties, interpolated
strings, classes and generics, JavaScript templates, destructuring
and methods, and C structures, includes and conditional compilation.
Only the named mode filter selects these inputs. The unfiltered seed
stream stays the same.

| Mode | Saved inputs | Saved differences before → after | Fresh `languages` differences before → after | Fresh `varied` differences before → after |
|---|---:|---:|---:|---:|
| C# | 1,077 | 46 → 0 | 15 → 0 | 25 → 0 |
| JavaScript | 1,007 | 41 → 4 | 23 → 0 | 36 → 5 |
| C | 1,102 | 40 → 0 | 14 → 0 | 63 → 0 |

Together the three modes matched **6,177 of 6,186** sessions, up from
5,883 on the same inputs. The nine differences are all in JavaScript.
Eight involve top-level statements, which Noel puts at column zero.
One involves the indentation of an arrow function body. All follow
the formatter choices in [design §15.5](../../docs/design.md) and
count as differences.

- During interactive indentation, the editor uses the tree recovered
  after a syntax error. The standalone formatter keeps its bracket
  fallback. In C an indentation failure can stop the current batch
  before any line in it changes.
- In C, motion treats a preprocessor conditional as a list. Typedefs
  and macros count as definitions. A nested function shows why the
  distinction between navigation and filling matters. `C-M-h` marks
  the outer function, while `M-q` reindents the inner one.
- In C# the character scan can pair quotes inside a broken declaration
  and skip a second comment starter. In JavaScript, filling a JSDoc
  description stops at the next tag. The checks cover point and undo
  as well as the resulting text. Redo also reports when a selective
  undo began a region sequence.

Twelve commands at every character boundary of the twelve input
documents gave 5,916 C#, 4,836 JavaScript and 4,452 C checks. All
15,204 matched. All 7,610 checks on 22 further examples, including
damaged declarations, nested functions and quotes inside comments,
also matched. A separate set of 3,105 probes matched on comment
editing, filling and undo in C# and JavaScript.

The 128 new paired cases are under `tests/oracle/cases/fuzz-mixed-*`.
Eight C# and four JavaScript cases now agree with their existing
recordings and left the exception lists. The batch suite has 3,778
exact matches and 43 reviewed differences. The C structure test also
checks backward list motion after a quoted include again.

### Other modes and headless tests

The 500 fresh `all` sessions produced 498 matches, up from 497 on
the previous binary. C# seed 2027923056 now matches. Lua seed
2027923224 indents the remainder of an unfinished function after
a transpose. Ruby seed 2027923426 preserves code line breaks when
Emacs joins them while filling. Both also differed on the previous
binary. Neither has a new exception.

Two wide replays gave the same outcomes on all 104,500 saved inputs,
17,000 additional language sessions and 2,500 general sessions from
earlier rounds. The last changes to C# and JavaScript filling came
after the wide build. Replaying the 6,186 target inputs and the
affected modes in the general sets again gave the same counts. The
combined reports are under `target/mixed-work/combined`.

The first headless run timed out on seed 2027921506. A large prefix
argument inserted a run of Unicode zero-width joiners in a Dart buffer.
Redisplay repeatedly segmented and copied a long cluster before
splitting off one character. Recognizing the display boundary first
lets that seed finish without `C-g`. A layout test checks wrapping,
column movement and an adjacent joined emoji. On the rerun all 2,000
sessions completed, 141 with `C-g`. All 500 narrowed sessions also
completed, 16 with `C-g`. Each session had 150 steps.

## Lua, CSS and HTML

The ninth replay gained **120 exact matches** over `07d4138` on
104,500 saved inputs. Every previous match held. Of the 120 gains,
117 came from these three modes in the expanded set. Reindenting
both sides of an existing line break with `C-u 0 RET` also fixed
Java seed 2027071081. In the original 4,000 sessions, Lua and CSS
each moved one reviewed result to matching, bringing that set to
3,993 matches and seven reviewed differences.

| Expanded set | Matches | Differences before | Differences now | Missing |
|---|---:|---:|---:|---:|
| Campaign | 99,566 | 495 | 378 | 56 |
| Reserve | 499 | 1 | 0 | 1 |
| Combined | 100,065 | 496 | 378 | 57 |

HCL and Terraform account for all missing recordings. Python (34),
Rust (32) and SQL (30) had the most recorded differences.

### Editing and movement

The three modes matched **6,063 of 6,063** inputs, up from 5,828.
Each mode added 500 `languages` and 500 filtered `varied` sessions.
The latter draw from three new documents per mode. They exercise Lua
loops, functions and tables, CSS selectors, dimensions and strings,
and HTML articles, lists and forms. They leave unfiltered seeds
unchanged.

| Mode | Saved inputs | Saved differences before → after | Fresh `languages` differences before → after | Fresh `varied` differences before → after |
|---|---:|---:|---:|---:|
| Lua | 1,011 | 40 → 0 | 13 → 0 | 17 → 0 |
| CSS | 1,025 | 40 → 0 | 24 → 0 | 26 → 0 |
| HTML | 1,027 | 37 → 0 | 14 → 0 | 24 → 0 |

- Lua now follows the parser's recovered structure when an edit
  breaks a block. It retains the open block's indentation while
  typing at the end of the buffer. A documentation comment's third
  dash belongs to its text.
- CSS uses the recovered tree for media queries and selectors.
  Wrapped dimensions can keep their column. Filling a comment
  measures its first line from the opening slash, even after code.
  Structural commands handle unfinished comments and quoted values
  split across parser errors.
- HTML motion pairs the brackets of an orphan closing tag and the
  quotes of an attribute missing its equals sign. Comment commands
  handle incomplete delimiters. Counting a region with `M-=` can
  temporarily give a tag's closing angle punctuation syntax when
  the opening angle falls outside the region.

At every cursor position on the 12 intact documents, 13,872 checks
of motion, marking and transposition matched. Short examples of
incomplete or unusual markup and styles added 2,376 HTML and 1,305
CSS checks, all matching. Another 940 checks covered HTML motion
after counting regions and editing near tag boundaries.

Of 116 new batch cases, 101 failed on the previous build. All now
match. Eight existing exceptions left the ledger, two in Lua and six
in CSS. The batch suite has 3,902 matches and 35 reviewed differences.
Two CSS exceptions retain deeper indentation while typing unfinished
blocks. Additional probes outside the session sets still show
differences in undo positions around CSS comment padding and in
wrapping multiline comments with leading stars.

### Other modes and headless tests

Of 23,000 additional sessions from earlier rounds, 22,865 matched.
Five improved, three in HTML and one each in Lua and CSS, including
Lua seed 2027923224 from the eighth replay. No previous match broke.
The new 500-session `all` run had 498 matches and the same two
differences as the previous build. Both are in text mode after
filling and undo. Seed 2028023345 differs in mark position and
2028023461 in which line breaks undo restores.

Both headless runs finished without a panic or hang. Of 2,000 regular
sessions, 92 took `C-g` to finish. All 500 narrowed sessions finished
without it. Each session had 150 steps.

## Python, Rust and MHTML

The tenth replay gained **85 exact matches** over `8a68568` on the
104,500 saved inputs. All previous matches held. Python gained 34,
Rust 32 and MHTML 18. The shared fill and undo changes also fixed the
point in text-mode seed 2027095899. The original 4,000 stayed at
3,993 matches and seven reviewed differences.

| Expanded set | Matches | Differences before | Differences now | Missing |
|---|---:|---:|---:|---:|
| Campaign | 99,651 | 378 | 293 | 56 |
| Reserve | 499 | 0 | 0 | 1 |
| Combined | 100,150 | 378 | 293 | 57 |

The 57 missing recordings are all in HCL and Terraform. The 30
SQL differences still depend on [earlier search state](#heex-bash-and-sql).
Bash and HCL have 28 differences each, followed by CMake with 27.

### Editing and movement

The three modes matched **6,125 of 6,141** inputs, up from 5,886.
Alongside the 3,141 saved inputs, each mode had 500 new `languages`
sessions and 500 filtered `varied` sessions. Each mode adds three
documents under that filter. Unfiltered seeds keep their old inputs.

| Mode | Saved matches | `languages` matches | `varied` matches | Differences before | Differences now |
|---|---:|---:|---:|---:|---:|
| Python | 1,072 / 1,072 | 500 | 500 | 107 | 0 |
| Rust | 1,041 / 1,041 | 500 | 500 | 82 | 0 |
| MHTML | 1,017 / 1,028 | 497 | 498 | 66 | 16 |

- Python keeps its initial indentation guess across edits. Prefixes
  on `DEL` count characters or columns within a tab and leave the kill
  ring alone. `C-M-h` runs `python-mark-defun`. The new inputs cover
  classes, a dictionary inside a function, interpolations, comments
  and triple-quoted strings. Position sweeps matched 8,227 editing
  probes, 1,296 damaged-block motions and 342 docstring undo probes.
- Rust uses the major mode's indentation rules when editing existing
  code. The standalone formatter retains its rustfmt rules. Comments,
  lifetimes, generics, closures and macro arguments exercise movement,
  filling and bracket matching. The four fixture texts matched at all
  11,726 command and position combinations. Five former indentation
  exceptions now match.
- MHTML chooses anchors for JavaScript and CSS in the page, including
  when a closing tag shares a line with code. `M-=` can leave a
  fragment of a script or style active for `C-M-t` until the next edit.
  The four pages matched all 1,968 `RET`, `TAB` and `M-j` probes.
  Additional indentation sweeps matched 816 combinations of tags,
  opening lines and closing lines, plus 136 boundary probes.

### Remaining differences

Twelve MHTML sessions exercise the [documented choice](../../docs/design.md)
to protect code during filling. GNU Emacs can join a comment and
executable statements as prose. The four other traces first diverge
in undo or redo position (2027006763 and 2027045220) or in `C-M-h`
after editing a closing tag (2027061792 and 2027088170). In 2027045220
the preceding transposition changes Emacs's undo history for text
properties. The same comment and redo keys on the resulting text
alone match. All 16 differences count against the result.

Outside these sessions, Python can keep a different margin for an
incomplete dictionary member. When filling an unterminated Python
string, noel preserves later unrelated code that Emacs can reindent.
Rust probes still found differences in transposition beside lifetimes
and in warnings for a closing parenthesis inside a line comment.
One of 591 MHTML fill and undo probes still differs in point.

### Other checks

Of 26,500 additional inputs from earlier rounds, 26,365 matched.
Two improved and all previous matches held. In 500 fresh `all`
sessions, 498 matched on both builds. The two unchanged differences
are HTML transposition (2028123018) and the error message after
quitting incremental search and attempting a yank (2028123321).

Both headless runs finished without a panic or hang. Of 2,000 regular
sessions, 84 took `C-g` to finish. Two of 500 narrowed sessions needed
it. Each session had 150 steps.

## Bash, HCL and CMake

The eleventh replay gained **100 exact matches** over `c11833f` across
the 104,500 saved inputs. All previous matches held. Bash and HCL
gained 28 each, CMake 27 and Terraform 17. The original 4,000 stayed at
3,993 matches and seven reviewed differences. No exception was added.

| Expanded set | Matches | Differences before | Differences now | Missing |
|---|---:|---:|---:|---:|
| Campaign | 99,751 | 293 | 193 | 56 |
| Reserve | 499 | 0 | 0 | 1 |
| Combined | 100,250 | 293 | 193 | 57 |

All 57 missing recordings timed out again when run individually in
fresh processes of the pinned Emacs with a six-second limit. These
28 HCL and 29 Terraform sessions still count as failed checks. The
30 SQL differences still depend on [earlier search state](#heex-bash-and-sql).
The next largest groups are Java (25), TypeScript (21) and Ruby (20).

### Editing and movement

Bash, HCL and CMake matched **6,073 of 6,117** sessions. The other
44 lacked an Emacs result. The 3,117 saved sessions were joined by
500 new `languages` and 500 filtered `varied` sessions per mode.
HCL and CMake gained three documents each under the filter. Bash
reused its existing documents. Unfiltered seeds kept their inputs.

| Mode | Saved matches | `languages` matches | `varied` matches | Differences before | Differences now | Missing |
|---|---:|---:|---:|---:|---:|---:|
| Bash | 1,035 | 500 | 500 | 63 | 0 | 0 |
| HCL | 1,004 | 492 | 492 | 93 | 0 | 44 |
| CMake | 1,050 | 500 | 500 | 77 | 0 | 0 |

- Bash recovers indentation after a line break splits a test, a
  command, a function or a case arm. Movement and killing respect
  shell words, comments and the newline delimiters of heredocs.
  All 8,430 command and position combinations on the fixture scripts
  matched, as did 3,575 movement and kill probes on edited examples.
- HCL and Terraform use block headers for motion, marking and
  reindentation. A broken parse can leave a quote spanning several
  lines or a hash inside a string. The character scan now handles
  these cases. Undo restores point after indentation. The 585
  indentation and undo probes matched. All 992 recorded sessions in
  the separate set of 1,021 saved Terraform inputs matched too.
- CMake handles argument continuations, bracket syntax, escaped hashes
  and comment edits. All 8,640 fixture position probes matched.
  A CMake session exposed a shared undo issue. After `M-/`, undo in a
  region can select the position saved by `dabbrev-expand` without
  selecting the replacement. All 60 variations matched.

The batch suite gained 120 cases. Of these, 102 failed on the previous
build and 18 protect existing behavior. The broken Terraform header
that once triggered a panic now has a recording. The headless test
still exercises filling a string whose final character is a newline.

### Remaining differences

Of 2,562 intermediate states from the originally differing sessions,
2,561 matched. In CMake seed 2027075562 the second region undo
leaves the modified flag set in noel. Emacs clears it. The final
state agrees. Other probes found remaining differences in indentation
after broken shell quotes and braces, HCL navigation with split
labels or braces on separate lines, and CMake filling and undo in
comments with repeated hashes. The session totals measure final
states only.

### Other checks

Of 30,000 additional sessions from earlier rounds, 29,866 matched.
Eight improved and all previous matches held. Two older Bash inputs
caught regressions during development. Tests now cover a split
parenthesized case header (2027710590) and a closing keyword after
a pattern (2027710610).

In 500 fresh `all` sessions, 498 matched on both builds. The two
text-mode differences are the mark after filling (2028223017) and
dynamic abbreviation expansion after undo (2028223307).

Both headless runs finished without a panic or hang. Of 2,000 regular
sessions, 72 took `C-g` to finish. None of the 500 narrowed sessions
needed it. Each session had 150 steps.

## Java, TypeScript and Ruby

The twelfth replay gained **72 exact matches** over `1a4a5bb` on the
104,500 saved inputs. No previous match regressed. The expanded set
gained 25 Java, 21 TypeScript and 20 Ruby matches. The original 4,000
gained one TypeScript and five Ruby matches, leaving 3,999 matches
and one reviewed difference in an Elixir string.

| Expanded set | Matches | Differences before | Differences now | Missing |
|---|---:|---:|---:|---:|
| Campaign | 99,817 | 193 | 127 | 56 |
| Reserve | 499 | 0 | 0 | 1 |
| Combined | 100,316 | 193 | 127 | 57 |

The 57 missing results are the same HCL and Terraform timeouts.
Of the 127 differences, 30 SQL sessions still depend on
[previous search state](#heex-bash-and-sql). The next largest groups
are JSON (17), text (17) and Elixir (13).

### Editing and movement

All **6,055 sessions** in the three modes matched. The first column
of results uses the expanded set and its reserve. Each mode also
had 500 new `languages` inputs and 500 new `varied` inputs. All 2,011
intermediate states checked in the 192 originally differing sessions
agreed with Emacs.

| Mode | Saved matches | `languages` matches | `varied` matches | Differences before | Differences now |
|---|---:|---:|---:|---:|---:|
| Java | 1,011 | 500 | 500 | 63 | 0 |
| TypeScript | 1,056 | 500 | 500 | 67 | 0 |
| Ruby | 988 | 500 | 500 | 62 | 0 |

- Java uses the recovered syntax tree for interactive indentation.
  Where a parameter list lacks a previous sibling to align with,
  explicit indentation can report an error while electric indentation
  stops quietly. Marking a method can include an unfinished Javadoc
  comment. Typing a closing bracket inside a string uses the parse
  up to point, including in a text block. All 16,275 Java probes
  across the four starting documents matched.
- TypeScript leaves an unmatched line alone, including a class after
  a decorator. Its rules distinguish statement blocks, declarations
  and expressions. Motion and matching-parenthesis feedback distinguish
  a parsed template substitution from a bare brace. All 9,408 probes
  across the four TypeScript documents matched, as did 1,422 more
  position and command combinations on template and function examples.
- Java and TypeScript can scan a list starting inside a line comment
  past the newline. A second `//` can hide the closer. When filling a
  region, both modes and JavaScript remove repeated comment leaders
  before wrapping. All 153 region fill, undo and redo probes matched.
- Ruby respects the terminator newline when moving out of a heredoc.
  It also recognizes interpolation inside a string for paragraph
  filling. With point on the `puts` line of the
  [class example](cases/misc-ruby-fill-class.case), explicit `M-q`
  joins the class onto one line. This can change the meaning of Ruby
  code. Undo restores the line breaks. The change affects explicit
  filling and leaves formatting on save alone.

The batch suite gained **137 cases**. Of those, 126 failed on the
previous build and 11 guard behavior that already agreed. Nine entries
left the review ledger, including the six full sessions and their
three reduced cases. Their original GNU recordings are unchanged.
The suite now has 4,320 cases, with 21 reviewed differences.

### Remaining differences

Extra movement probes on deliberately broken input matched at 3,248
of 3,269 positions and commands. Ten differences concern leaving a
string parsed inside an unfinished Java block comment. The other 11
involve incomplete Ruby strings and interpolations. Separately, a
trailing comment on a Ruby heredoc opener can cause Emacs to treat
code after the terminator as string text. Noel ends the special
handling at the terminator. This accounted for 82 differences in
382 focused probes, all on `M-q`. These checks are outside the
session totals.

### Other checks

Of 33,500 additional inputs from earlier rounds, 33,366 matched,
118 differed and 16 lacked a recording. All previous matches held.
Seventeen Ruby inputs from the [fifth replay](#tsx-php-and-ruby)
and Ruby seed 2027923426 now match. The 500 new `all` sessions
matched on both builds.

Both headless runs completed without a panic or hang. Of 2,000
regular sessions, 57 took `C-g` to finish. None of the 500 narrowed
sessions needed it. Each session had 150 steps.

## JSON, text and Elixir

The thirteenth replay gained **48 exact matches** over `478acba` on
104,500 saved inputs. All previous matches held. The original 4,000
now all match, including the last reviewed result, Elixir seed
2026122053. The expanded set gained 17 JSON, 16 text, 13 Elixir and
one Bazel match.

| Saved inputs | Matches | Differences before | Differences now | Missing |
|---|---:|---:|---:|---:|
| Campaign | 99,864 | 127 | 80 | 56 |
| Reserve | 499 | 0 | 0 | 1 |
| Expanded total | 100,363 | 127 | 80 | 57 |

The 57 missing results are the same HCL and Terraform timeouts.
The largest groups of differences were SQL (30), MHTML (11), Go
(10), Bazel (10) and Protobuf (9).

### Editing and movement

| Mode | Saved matches / inputs | First 500 fresh, differences before → now | Next 500 fresh, differences before → now |
|---|---:|---:|---:|
| JSON | 1,089 / 1,089 | 5 → 0 | 15 → 0 |
| Text | 68,194 / 68,195 | 0 → 0 | 0 → 0 |
| Elixir | 1,079 / 1,079 | 10 → 0 | 13 → 0 |

Saved counts here include the original and expanded sets. Text includes
any session starting in text mode, including window and minibuffer
exercises. Fresh profiles were `languages` and `varied` for JSON and
Elixir, `text` and `workflows` for text. The filtered JSON documents
exercise arrays containing non-ASCII text, escaped quotes and nested
structures. Unfiltered seed streams are unchanged.

- JSON motion follows the syntax at point inside strings and after
  incomplete edits. Apparent line comments inside broken strings can
  fill as prose. [Selective undo](cases/fuzz-jte-json-fill-selective-undo.case)
  can reverse a line join independently of the following indentation.
  Symbol motion recognizes combining marks. Comment alignment respects
  tabs after multibyte characters.
- In text, `M-q` keeps track of the order of joins, indentation removal
  and space normalization for undo and redo. After `M-/ SPC`, another
  `M-/` can insert the next word from the same source. Query replace
  started from incremental search includes the current match in a
  selection that ends inside it.
- Elixir follows Emacs when indenting literal text, interpolation and
  heredoc delimiters. **This can change a string's value.** All 17
  earlier [literal differences](#string-contents) now match. The two
  related entries were removed from the exception ledger. From a
  comment opener, forward motion can skip a pipeline operator and
  reach the following call.
- `C-x 4 b` remembers windows that displayed the requested buffer and
  prefers full-width windows among the remaining candidates. All 96
  split-window probes matched. Switching to the help buffer after
  `C-u C-x =` matched for all 95 printable ASCII characters in text
  mode, plus tab, newline and DEL.

The batch suite gained 99 cases. Of these, 82 differed at `478acba`.
All 776 intermediate states recorded for the differing JSON and
Elixir sequences matched.

### Reproducible recordings

The batch harness clears match data after parsing the key description.
Previously a failed SQL statement search could reuse positions in that
description. Persistent workers also clear the encoding scratch buffer
between files. A previous file containing `Zoë` could leave an unrelated
word such as `users` available to `M-/` in the next case.

Rerecording all 2,530 SQL inputs changed exactly the 73 results
identified in the [SQL investigation](#heex-bash-and-sql). All 2,530
then matched. Thirty of the original differences are in the expanded
set and 43 are in earlier supplementary runs. The tables retain the
original GNU states. Searches during editing can still affect later
SQL motion.

Text seed 2027098243 used `M-/` to insert a temporary directory name,
then removed its first two letters. The remaining fragment included a
random suffix. Both runners now use the same basename under private
parents. Two fresh recordings agreed on all 46 prefixes checked across
five text workflows, including this one. The archived text result
still counts as a difference.

### Other checks

Of 37,000 earlier supplementary inputs, 36,877 matched, 107 differed
and 16 lacked recordings. Eleven gained matches and none lost one.
All 500 new `all` sessions matched, up from 499 on the previous build.
The headless fuzzer finished 2,000 ordinary and 500 narrowed sessions
of 150 steps with no panic or hang. It used `C-g` to finish 99 ordinary
sessions and no narrowed sessions.

Further probes found differences when transposing expressions in
damaged Elixir strings, filling malformed JSON at some positions and
displaying non-ASCII character properties. Four raw control characters
also differed in the file encoding reported by character help.

## MHTML, Go and Bazel

The fourteenth replay gained **30 exact matches** over `2cf3d98`.
All previous matches held, including all 4,000 original review inputs.

| Saved inputs | Matches | Differences before | Differences now | Missing |
|---|---:|---:|---:|---:|
| Campaign | 99,894 | 80 | 50 | 56 |
| Reserve | 499 | 0 | 0 | 1 |
| Expanded total | 100,393 | 80 | 50 | 57 |
| Including original review | 104,393 | 80 | 50 | 57 |

The 57 missing results remain the HCL and Terraform timeouts. The
50 differences include 30 SQL sessions and one text session that match
with the corrected harness. The other groups are Protobuf (9),
Markdown (5), JavaScript (4) and MHTML (1).

### Mode results

| Mode | Saved matches / inputs | First 500 fresh, differences before → now | Next 500 fresh, differences before → now |
|---|---:|---:|---:|
| MHTML | 1,081 / 1,082 | 14 → 0 | 13 → 0 |
| Go | 1,066 / 1,066 | 6 → 0 | 17 → 0 |
| Bazel | 1,054 / 1,054 | 9 → 0 | 38 → 0 |

Each mode gained ten saved matches. The fresh sets used `languages`
and `varied`, respectively. Filtering `varied` to Bazel adds two
BUILD files and a Starlark rule file. Unfiltered inputs are unchanged.

- In MHTML, explicit paragraph filling can join an embedded comment
  and the code below it. For example, moving a JavaScript statement
  onto a `//` line can disable it. The headless test verifies undo
  across both a style and a script. Other changes cover damaged tags,
  CSS indentation, comment editing, word and sentence motion, dynamic
  abbreviation and selecting functions after editing a closing tag.
- In Go, the first statement of a block takes the block's indentation.
  Interactive indentation leaves subsequent statements where they are.
  The standalone rules retain their gofmt behavior. The character scan
  treats backquotes as punctuation, so brackets and comment starters
  inside raw literals affect movement, transposition and comment editing.
- Bazel uses its syntax for strings and hashes in structural motion,
  including incomplete lists, docstrings and trailing comments. Filling
  handles repeated comment prefixes and the point restored by redo.

### Remaining difference and checks

Of 1,549 intermediate states from 147 previously differing sessions,
1,548 matched. In MHTML seed 2027045220, after `C-x C-; C-/ C-?`,
Emacs leaves point at 52 and Noel at 36. All other recorded fields
agree. Emacs recorded an extra undo entry for the `fontified` text
property. Noel does not keep that property in its undo history.
This remains a failing comparison.

All 101 new case pairs matched the pinned Emacs. On the previous
build 94 failed and seven already matched. Six Go exceptions were
removed. Additional checks included 124 sequences that change the
syntax of a script or style, 3,492 probes in Go raw literals and
510 probes of Bazel comment filling. All matched.

A separate sweep at every character position in short MHTML examples
matched 3,440 of 3,476 checks. Eighteen differences involved structural
motion in damaged tags, 13 involved removing multiline CSS comments,
one involved comment insertion and four involved dynamic abbreviation.

Across 40,500 earlier supplementary sessions, 40,396 matched, 88
differed and 16 lacked recordings. The changes gained 14 matches in
Go and five in MHTML. All 500 new `all` sessions matched. The
headless fuzzer ran 2,000 ordinary and 500 narrowed sessions of 150
steps without a panic or hang. It used `C-g` to end 223 ordinary
sessions and 18 narrowed ones.

## Protobuf, Markdown and JavaScript

The fifteenth replay gained **17 exact matches** over `eeba3ce`.
All previous matches held. The three modes accounted for 18
differences in the saved inputs. One Markdown result contains part
of a random directory name and still differs from the saved text.

| Saved inputs | Matches | Differences before | Differences now | Missing |
|---|---:|---:|---:|---:|
| Campaign | 99,911 | 50 | 33 | 56 |
| Reserve | 499 | 0 | 0 | 1 |
| Expanded total | 100,410 | 50 | 33 | 57 |
| Including original review | 104,410 | 50 | 33 | 57 |

### Mode results

| Mode | Saved matches / inputs | First 500 fresh, differences before → now | Next 500 fresh, differences before → now |
|---|---:|---:|---:|
| Protobuf | 1,036 / 1,036 | 6 → 0 | 5 → 0 |
| Markdown | 1,023 / 1,024 | 1 → 0 | 30 → 1 |
| JavaScript | 1,056 / 1,056 | 6 → 0 | 12 → 0 |

The last two columns compare against the first recordings of the
`languages` and `varied` runs. All 3,000 matched in a second live
run. In Markdown seed 2028610895 the first key was `TAB` in a table.
A fresh Emacs process can handle that key before the table keymap
is active. A worker that has already visited a table can align it
immediately. The [regression case](cases/fuzz-pmj-md-table-tab-delimiter.case)
moves forward and back before pressing `TAB` so the mode has run its
post-command hook. The first recording remains in the count. Filtering
`varied` to Protobuf or Markdown adds three documents for each. The
unfiltered generator keeps its old sequence.

- Protobuf scans double-quoted strings across parser errors and
  recognizes an incomplete declaration when its keyword is the next
  token. Comment continuation, filling and undo now agree on more
  partially edited definitions.
- Markdown handles folded headings, paired backquotes, indentation
  within fences and realigning table cells around point and mark.
  The batch snapshot sees point before the editor moves it out of
  hidden text. A subsequent key still uses the adjusted point.
  Adaptive filling can remove an emphasis marker when joining lines.
- In JavaScript the first token anchors top-level indentation.
  Split initializers and arrow bodies align with their declared
  names. The standalone formatter is unchanged. Other changes cover
  comments, template literals, filling a region and undo.
- A general run exposed Bash indentation after crossing a closing
  brace and a commented-out `fi`. Fixing it also resolved an older
  Bash session. All 500 general inputs matched.

All 943 command prefixes from 84 affected sessions matched. All 80
new batch cases passed, including 74 that failed on the previous
build. Five JavaScript and three Markdown exceptions were removed.
Position checks also covered 24,872 Protobuf probes, 2,400 Markdown
motion probes, 406 folded-heading checks, 1,588 JavaScript indentation
and editing checks and 66 JavaScript fill checks. Further probes
still found differences in malformed tables, undo after repeated
block quotes, indentation under a mismatched fence language and
incomplete shell syntax.

The headless fuzzer ran 2,000 ordinary and 500 narrowed sessions
of 150 steps without a panic or hang. It used `C-g` to end 98
ordinary sessions and no narrowed sessions.

### Remaining comparisons

The 57 missing recordings remain the HCL and Terraform timeouts.
Of the 33 differences, 30 SQL inputs and one text input match under
the current harness, as does Markdown seed 2027040773. In that case
`M-/` inserted a directory name that subsequent edits partially
replaced. The [current case](cases/fuzz-pmj-md-directory.case) uses
the stable directory name shared by both runners.

MHTML seed 2027045220 still differs in point after redoing a comment
edit. The [terminal test](../oracle-tty/cases/fuzz-pmj-mhtml-redo-80x24.case)
uses `M-x comment-line` and `M-x undo-redo` for the two bindings an
ordinary terminal cannot encode. With redisplay between commands,
both editors leave point at 36. Sending all commands together or
disabling font locking can give 52 in Emacs, as in the batch
recording. Noel keeps the result observed with redisplay.

Of 44,000 earlier supplementary inputs, 43,903 matched, 81 differed
and 16 lacked recordings. The gains were five JavaScript, one
Markdown and one Bash session. Recording the remaining 81 again
with the current harness resolved the 43 SQL differences. The
remaining differences are in Bash (37) and HTML (1).

Across 434 prefixes of those 38 sessions, the first differing key in
Bash was `M-j` in 12, `RET` in seven, `TAB` in six, `C-M-\` in four,
`M-;` in three, `C-M-u` and `C-M-b` in two each and `M-q` in one.
The HTML case (2028123018) first differs on `C-M-t` in a damaged tag.

## Bash editing

The sixteenth replay gained **37 exact matches** over `8c10c1a`, all
in the supplementary Bash sessions. Every previous match held.
The supplementary set now includes the 3,500 inputs added in the
fifteenth round. The counts use the original Emacs recordings.

| Saved inputs | Matches | Differences before | Differences now | Missing |
|---|---:|---:|---:|---:|
| Campaign | 99,911 | 33 | 33 | 56 |
| Reserve | 499 | 0 | 0 | 1 |
| Original review | 4,000 | 0 | 0 | 0 |
| Primary total | 104,410 | 33 | 33 | 57 |
| Supplementary | 47,439 | 82 | 45 | 16 |

All 1,095 primary and 2,084 supplementary Bash sessions matched.
Of 500 fresh Bash inputs per profile, 12 in `languages` and 30 in
`varied` differed on the previous build. A further 500 general
inputs found one C# difference. All 1,500 matched on replay and
again in a second run against live Emacs. The 422 command prefixes
from the 37 saved sessions and 493 from the 43 fresh sessions all
matched. Of the 88 new batch cases, 86 failed on the previous build.

- Interactive Bash indentation uses the surviving parts of a
  function header, conditional, loop or pattern to find the next
  column. A `case` arm ending after a multiline string can still
  return to the pattern column. A closing parenthesis separated
  from a function signature can supply an indentation anchor.
  [Adjacent parentheses](cases/fuzz-sh-function-adjacent-close.case)
  behave differently.
- A here document can extend to its exact terminator even after
  the parser loses the body. Indentation after it can use the
  command that opened the redirect. With a bare variable after
  `<<`, comment and fill commands can see shell syntax on the
  following lines. Filling an empty comment into another preserves
  the original padding and adds the joining space.
- Expression motion recognizes quoted words and expansions within
  a pattern. A bracket inside a comment can pair with a bracket in
  code on the next line. Backward motion in an unfinished here
  document can still reach the opening newline.
- In C#, a stray operator after a closed declaration no longer
  indents a new line as if it were inside an open block.

All 12,005 earlier Bash position checks and 5,916 C# checks matched.
Separate exploratory checks at 1,327 positions in incomplete examples
found 252 differences, down from 583. These probes still expose gaps
in indentation under malformed patterns and tests. Across 5,037
additional Bash motion checks, differences fell from 219 to 116,
including some in partially quoted strings and damaged here documents.
All 165 checks for pattern motion and bracket matching passed.
None of these sets lost a match.

The headless fuzzer ran 2,000 ordinary and 500 narrowed sessions of
150 steps without a panic or hang. It used `C-g` to end 59 ordinary
sessions and one narrowed session.

### Remaining comparisons

Recording the 78 differences again with the current harness gave
76 matches, including all 73 SQL inputs, one text input and both
Markdown inputs. The original counts above retain these differences.
In HTML seed 2028123018, `C-M-t` still transposes different text
in a damaged tag. In MHTML seed 2027045220, point after redo still
differs in batch mode. The [terminal case](../oracle-tty/cases/fuzz-pmj-mhtml-redo-80x24.case)
matches with redisplay between commands.

The 73 missing recordings are separate failures in HCL (44) and
Terraform (29). Of those inputs, 68 include `C-M-h` or `C-M-e`.
That count alone does not identify which command timed out.

## HTML and HCL

The seventeenth replay resolved the last reproducible HTML difference
from `cf99a78`. All 2,188 archived HTML sessions matched, and every
previous match held. The supplementary set includes the 1,500 inputs
from the Bash round. The counts retain the original recordings.

| Saved inputs | Matches | Differences before | Differences now | Missing |
|---|---:|---:|---:|---:|
| Campaign | 99,911 | 33 | 33 | 56 |
| Reserve | 499 | 0 | 0 | 1 |
| Original review | 4,000 | 0 | 0 | 0 |
| Primary total | 104,410 | 33 | 33 | 57 |
| Supplementary | 48,940 | 45 | 44 | 16 |
| Total | 153,350 | 78 | 77 | 73 |

Of the 77 differences, 76 matched in new Emacs recordings, including
all 73 SQL inputs, two Markdown inputs and one text input. MHTML
seed 2027045220 still differs in point after redo in batch mode.
The [terminal test](../oracle-tty/cases/fuzz-pmj-mhtml-redo-80x24.case)
matches with redisplay between commands.

### Editing and movement

In seed 2028123018, the first difference was the second `C-M-t`.
Deleting a quote, transposing expressions and joining lines left
point just after `"id= a"b"`. Emacs moves the entire `"b"`, including
the quote the parser assigned to the preceding value. Noel now
pairs quotes from point when scanning across attributes. Both the
[edit sequence](cases/fuzz-ht-html-transpose-after-join.case) and a
[single transposition](cases/fuzz-ht-html-transpose-attribute.case)
are in the suite.

Of 500 fresh HTML inputs per profile, six in `languages` and three
in `varied` differed on the previous build. A further 500 general
inputs exposed two differences. All 1,500 matched on replay and on
a second live run. All 12 command prefixes of the archived HTML
sequence and 129 from the 11 new differences also matched.

- HTML motion now handles a damaged declaration and a declaration
  inside a comment differently. Filling a paragraph respects the
  sentence ending at a closing tag and the positions of point and
  mark when undoing and redoing the join. Indenting an empty region
  leaves the closing tag in place.
- TypeScript motion recognizes a comment even when a syntax error
  splits its opening delimiter into two tokens. Typing a closer
  with a zero repeat count checks for a matching opener if the
  preceding character is that closer.

The suite gained 42 batch cases, of which 31 failed on the previous
build. Across 12,944 separate checks of commands at different HTML
positions, differences fell from 582 to 62 without losing a match.
The remaining probes include motion across the end of a malformed
tag and the next element. Further experiments still found differences
around damaged TypeScript comments and explicit invocation of
`self-insert-command` with a zero argument.

The headless fuzzer ran 2,000 ordinary and 500 narrowed sessions of
150 steps without a panic or hang. It used `C-g` to end 54 ordinary
sessions and no narrowed sessions.

### HCL and Terraform timeouts

All 73 missing recordings stalled in the HCL package's
`hcl-end-of-defun`. Terraform mode inherits the same implementation.
The following counts identify the first command that hung in each
session, including commands that call the block scan indirectly.

| Mode | `C-M-h` mark-defun | `C-M-e` end of block | `M-q` fill-paragraph | Total |
|---|---:|---:|---:|---:|
| HCL | 22 | 15 | 7 | 44 |
| Terraform | 12 | 13 | 4 | 29 |
| Total | 34 | 28 | 11 | 73 |

The scan waits for the nesting depth to drop below the depth it
measured after an opening brace. At the buffer end, repeating the
search can leave both point and depth unchanged. In 45 sessions the
chosen brace was in code, in 17 it was in a string and in 11 it
was in a comment. A minimal reproducer in either mode is a buffer
containing just `x{`, with point at the start. Each command hangs
when invoked separately. A closing brace on its own line gives
the scan a way to finish.

Stack samples showed the same position and depth on repeated
iterations. A separate run in fresh Emacs processes without the
instrumentation confirmed the boundary for all 73 inputs. Every
prefix ending immediately before the command completed within
0.07 CPU seconds, and noel matched the recorded state. Each prefix
including the command reached the 0.52 CPU second limit. The
original sessions remain missing.

Noel stops at the accessible buffer end. Two headless tests in
[`oracle.rs`](../../crates/noel-core/tests/oracle.rs) check unfinished
blocks and strings in both modes and run all 73 complete inputs with
a time limit. They use the original seeds and check a digest of the
generated cases. Six batch controls cover the three commands on
balanced blocks with a brace inside a string.

## Reproduction

The [run instructions](README.md#campaigns-and-replay) describe the
per-seed JSON Lines recordings, TSV reports and offline replay. The
recordings live under `target/fuzz-work/{ordinary,campaign,reserve}`
in the campaign workspace. The first replay reports are in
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
NOEL_FUZZ_PROFILE=languages NOEL_FUZZ_MODE=toml-ts-mode NOEL_FUZZ_REDUCE=0 \
    just oracle-fuzz 500 2027300000
NOEL_FUZZ_PROFILE=languages NOEL_FUZZ_MODE=sql-mode NOEL_FUZZ_REDUCE=0 \
    just oracle-fuzz 500 2027300500
NOEL_FUZZ_PROFILE=languages NOEL_FUZZ_MODE=markdown-ts-mode NOEL_FUZZ_REDUCE=0 \
    just oracle-fuzz 500 2027301000
NOEL_FUZZ_PROFILE=all just oracle-fuzz 500 2027312000
just fuzz 2000 2027310000
NOEL_FUZZ_NARROW=1 just fuzz 500 2027313000
for profile in languages config; do
    if [ "$profile" = languages ]; then first=2027400000; else first=2027410000; fi
    for mode in yaml-ts-mode go-mod-ts-mode dockerfile-ts-mode; do
        NOEL_FUZZ_PROFILE="$profile" NOEL_FUZZ_MODE="$mode" NOEL_FUZZ_REDUCE=0 \
            just oracle-fuzz 500 "$first"
        first=$((first + 500))
    done
done
NOEL_FUZZ_PROFILE=all just oracle-fuzz 500 2027423000
NOEL_FUZZ_PROFILE=config NOEL_FUZZ_REDUCE=0 just oracle-fuzz 500 2027424000
just fuzz 2000 2027420000
NOEL_FUZZ_NARROW=1 just fuzz 500 2027422000
for profile in languages varied; do
    if [ "$profile" = languages ]; then first=2027500000; else first=2027510000; fi
    for mode in makefile-gmake-mode elixir-ts-mode go-work-ts-mode; do
        NOEL_FUZZ_PROFILE="$profile" NOEL_FUZZ_MODE="$mode" NOEL_FUZZ_REDUCE=0 \
            just oracle-fuzz 500 "$first"
        first=$((first + 500))
    done
done
NOEL_FUZZ_PROFILE=all just oracle-fuzz 500 2027523000
just fuzz 2000 2027520000
NOEL_FUZZ_NARROW=1 just fuzz 500 2027522000
for profile in languages varied; do
    if [ "$profile" = languages ]; then first=2027600000; else first=2027610000; fi
    for mode in tsx-ts-mode php-ts-mode ruby-ts-mode; do
        NOEL_FUZZ_PROFILE="$profile" NOEL_FUZZ_MODE="$mode" NOEL_FUZZ_REDUCE=0 \
            just oracle-fuzz 500 "$first"
        first=$((first + 500))
    done
done
NOEL_FUZZ_PROFILE=all just oracle-fuzz 500 2027623000
just fuzz 2000 2027620000
NOEL_FUZZ_NARROW=1 just fuzz 500 2027622000
for profile in languages varied; do
    if [ "$profile" = languages ]; then first=2027700000; else first=2027710000; fi
    for mode in heex-ts-mode bash-ts-mode sql-mode; do
        NOEL_FUZZ_PROFILE="$profile" NOEL_FUZZ_MODE="$mode" NOEL_FUZZ_REDUCE=0 \
            just oracle-fuzz 500 "$first"
        first=$((first + 500))
    done
done
NOEL_FUZZ_PROFILE=all just oracle-fuzz 500 2027723000
just fuzz 2000 2027720000
NOEL_FUZZ_NARROW=1 just fuzz 500 2027722000
for profile in languages varied; do
    if [ "$profile" = languages ]; then first=2027800000; else first=2027810000; fi
    for mode in diff-mode go-ts-mode c++-ts-mode; do
        NOEL_FUZZ_PROFILE="$profile" NOEL_FUZZ_MODE="$mode" NOEL_FUZZ_REDUCE=0 \
            just oracle-fuzz 500 "$first"
        first=$((first + 500))
    done
done
NOEL_FUZZ_PROFILE=all just oracle-fuzz 500 2027823000
just fuzz 2000 2027820000
NOEL_FUZZ_NARROW=1 just fuzz 500 2027822000
for profile in languages varied; do
    if [ "$profile" = languages ]; then first=2027900000; else first=2027910000; fi
    for mode in csharp-ts-mode js-ts-mode c-ts-mode; do
        NOEL_FUZZ_PROFILE="$profile" NOEL_FUZZ_MODE="$mode" NOEL_FUZZ_REDUCE=0 \
            just oracle-fuzz 500 "$first"
        first=$((first + 500))
    done
done
NOEL_FUZZ_PROFILE=all just oracle-fuzz 500 2027923000
just fuzz 2000 2027920000
NOEL_FUZZ_NARROW=1 just fuzz 500 2027922000
for profile in languages varied; do
    if [ "$profile" = languages ]; then first=2028000000; else first=2028010000; fi
    for mode in lua-ts-mode css-ts-mode html-ts-mode; do
        NOEL_FUZZ_PROFILE="$profile" NOEL_FUZZ_MODE="$mode" NOEL_FUZZ_REDUCE=0 \
            just oracle-fuzz 500 "$first"
        first=$((first + 500))
    done
done
NOEL_FUZZ_PROFILE=all just oracle-fuzz 500 2028023000
just fuzz 2000 2028020000
NOEL_FUZZ_NARROW=1 just fuzz 500 2028022000
for profile in languages varied; do
    if [ "$profile" = languages ]; then first=2028100000; else first=2028110000; fi
    for mode in python-ts-mode rust-ts-mode mhtml-ts-mode; do
        NOEL_FUZZ_PROFILE="$profile" NOEL_FUZZ_MODE="$mode" NOEL_FUZZ_REDUCE=0 \
            just oracle-fuzz 500 "$first"
        first=$((first + 500))
    done
done
NOEL_FUZZ_PROFILE=all just oracle-fuzz 500 2028123000
just fuzz 2000 2028120000
NOEL_FUZZ_NARROW=1 just fuzz 500 2028122000
for profile in languages varied; do
    if [ "$profile" = languages ]; then first=2028200000; else first=2028210000; fi
    for mode in bash-ts-mode hcl-mode cmake-ts-mode; do
        NOEL_FUZZ_PROFILE="$profile" NOEL_FUZZ_MODE="$mode" NOEL_FUZZ_REDUCE=0 \
            just oracle-fuzz 500 "$first"
        first=$((first + 500))
    done
done
NOEL_FUZZ_PROFILE=all just oracle-fuzz 500 2028223000
just fuzz 2000 2028220000
NOEL_FUZZ_NARROW=1 just fuzz 500 2028222000
for profile in languages varied; do
    if [ "$profile" = languages ]; then first=2028300000; else first=2028310000; fi
    for mode in java-ts-mode typescript-ts-mode ruby-ts-mode; do
        NOEL_FUZZ_PROFILE="$profile" NOEL_FUZZ_MODE="$mode" NOEL_FUZZ_REDUCE=0 \
            just oracle-fuzz 500 "$first"
        first=$((first + 500))
    done
done
NOEL_FUZZ_PROFILE=all just oracle-fuzz 500 2028323000
just fuzz 2000 2028320000
NOEL_FUZZ_NARROW=1 just fuzz 500 2028322000
for profile in languages varied; do
    if [ "$profile" = languages ]; then first=2028400000; else first=2028410000; fi
    NOEL_FUZZ_PROFILE="$profile" NOEL_FUZZ_MODE=json-ts-mode NOEL_FUZZ_REDUCE=0 \
        just oracle-fuzz 500 "$first"
    NOEL_FUZZ_PROFILE="$profile" NOEL_FUZZ_MODE=elixir-ts-mode NOEL_FUZZ_REDUCE=0 \
        just oracle-fuzz 500 "$((first + 1000))"
done
NOEL_FUZZ_PROFILE=text NOEL_FUZZ_REDUCE=0 just oracle-fuzz 500 2028400500
NOEL_FUZZ_PROFILE=workflows NOEL_FUZZ_REDUCE=0 just oracle-fuzz 500 2028410500
NOEL_FUZZ_PROFILE=all just oracle-fuzz 500 2028423000
just fuzz 2000 2028420000
NOEL_FUZZ_NARROW=1 just fuzz 500 2028422000
for profile in languages varied; do
    if [ "$profile" = languages ]; then first=2028500000; else first=2028510000; fi
    for mode in mhtml-ts-mode go-ts-mode bazel-mode; do
        NOEL_FUZZ_PROFILE="$profile" NOEL_FUZZ_MODE="$mode" NOEL_FUZZ_REDUCE=0 \
            just oracle-fuzz 500 "$first"
        first=$((first + 500))
    done
done
NOEL_FUZZ_PROFILE=all just oracle-fuzz 500 2028523000
just fuzz 2000 2028520000
NOEL_FUZZ_NARROW=1 just fuzz 500 2028522000
for profile in languages varied; do
    if [ "$profile" = languages ]; then first=2028600000; else first=2028610000; fi
    for mode in protobuf-ts-mode markdown-ts-mode js-ts-mode; do
        NOEL_FUZZ_PROFILE="$profile" NOEL_FUZZ_MODE="$mode" NOEL_FUZZ_REDUCE=0 \
            just oracle-fuzz 500 "$first"
        first=$((first + 500))
    done
done
NOEL_FUZZ_PROFILE=all just oracle-fuzz 500 2028623000
just fuzz 2000 2028620000
NOEL_FUZZ_NARROW=1 just fuzz 500 2028622000
NOEL_FUZZ_PROFILE=languages NOEL_FUZZ_MODE=bash-ts-mode NOEL_FUZZ_REDUCE=0 \
    just oracle-fuzz 500 2028700000
NOEL_FUZZ_PROFILE=varied NOEL_FUZZ_MODE=bash-ts-mode NOEL_FUZZ_REDUCE=0 \
    just oracle-fuzz 500 2028710000
NOEL_FUZZ_PROFILE=all just oracle-fuzz 500 2028723000
just fuzz 2000 2028720000
NOEL_FUZZ_NARROW=1 just fuzz 500 2028722000
NOEL_FUZZ_PROFILE=languages NOEL_FUZZ_MODE=html-ts-mode NOEL_FUZZ_REDUCE=0 \
    just oracle-fuzz 500 2028800000
NOEL_FUZZ_PROFILE=varied NOEL_FUZZ_MODE=html-ts-mode NOEL_FUZZ_REDUCE=0 \
    just oracle-fuzz 500 2028810000
NOEL_FUZZ_PROFILE=all just oracle-fuzz 500 2028823000
just fuzz 2000 2028820000
NOEL_FUZZ_NARROW=1 just fuzz 500 2028822000
cargo test -p noel-core --test oracle hcl_
```

Runs with remaining differences or missing recordings exit unsuccessfully.
A fresh run on a later build may give different outcomes or reductions.
