# Terminal Emacs compatibility after the review

## Filling across line breaks

All 500 mixed sessions starting at seed `2029810000` now match the
pinned Emacs. Two differences also reproduced on `869a5fd`.

- When filling text joins lines beside Han or kana without a space,
  undo restores the original point. Two recordings check
  [the selection after redo](../tests/oracle/cases/undo-fill-cjk-region.case)
  and [a paragraph with both kinds of joins](../tests/oracle/cases/undo-fill-cjk-mixed.case).
- In HEEx, `M-q` removes the padding in an empty comment after a tag
  when [an empty line precedes the tag](../tests/oracle/cases/fill-heex-empty-line.case).

Separate text-mode probes found a remaining spacing difference after
punctuation. With point at the start, `M-q` on `abc.\n漢` produces
`abc.漢` in Noel and `abc. 漢` in Emacs. On `abc\n漢字。\nABC`, Noel
adds a space before `ABC` and Emacs joins the lines without one.

## Undoing an unchanged fill

Undo and redo now clear the selection after a fill that leaves the
same line breaks in place. Selective undo can also restore just the
saved position, which leaves the selection active. The
[undo](../tests/oracle/cases/undo-unchanged-fill-undo.case) and
[redo](../tests/oracle/cases/undo-unchanged-fill-redo.case) recordings
cover both an empty region and a selected paragraph. All 500 cases
in the mixed run starting at seed `2029790000` matched the pinned
Emacs after the fix.

## Longer editing sessions

Twelve batch recordings, twelve terminal recordings and six traced
Rust sessions exercise edits across files, windows and editor restarts.
The [coverage report](command-coverage.md) at that point included 5,365 cases and
421 checked outcomes. All 2,500 generated handoffs matched the pinned
Emacs. The [testing guide](testing-coverage.md#longer-editing-sessions)
gives the command and seed for repeating the comparison.

- **Recovery.** Renaming a recovered draft and then reusing its old
  name could let a save delete the wrong copy. Recovery now follows
  renames and failed writes to a new path. If another buffer visits
  the destination, Noel asks for confirmation and keeps independent
  copies. [Restart tests](../crates/noel-core/src/files/recovery.rs)
  verify which text survives after saving one version.
- **Project search.** A replacement can resume after a skipped file
  without revisiting a completed one. In search results, `r` uses the
  original regexp and starts after the current result, even when
  [two hits share a line](../tests/oracle/cases/session-project-selective.case).
- **Window state.** After restoring a split, `Isearch` and the current
  match appear in every view of the searched buffer. Only the search
  window highlights the remaining matches. All 210 portable terminal
  recordings matched both executables, including sessions that end
  during a search, a replacement or a write prompt.
- **Refactoring.** The recordings check a declined and retried
  [cross-file rename](../tests/oracle/cases/session-dev-rename.case)
  and [extracting and formatting a helper](../tests/oracle/cases/session-dev-extract.case).
  A scripted server also checks a failed two-file fix, the retry and
  independent undo and save in both buffers.

**When matches move, Noel stops.** In a probe with edits between the
search and replacement, the pinned Emacs changed unrelated text at
an old position. Noel checks the live match positions before editing
each file. The [Dired regression test](../crates/noel-core/tests/project_commands.rs)
covers a multibyte insertion and a buffer restriction. The reviewed
batch and terminal exception lists are unchanged.

## Successful returns in two distinct cases

All 18 commands with just one successful case now have at least two.
That pass counted 554 such commands across 5,335 cases. The other two,
`keyboard-quit` and `isearch-cancel`, signal a quit by design. The
[checklist](../crates/noel-core/tests/support/behaviors.tsv) reached
391 outcomes. A `+` before a command requires a successful
return in that particular case.

This pass added 40 batch recordings, 18 terminal recordings and two
traced Rust workflows. They cover project commands, file operations,
refactoring and undo, outline and diff navigation, and moving from a
Markdown code block to a definition in another file. The comparisons
caught several differences.

- `insert-buffer` now respects narrowing in the source. In Dired,
  `M-- D` deletes the file at point after confirmation, while `M-- 1 D`
  selects the preceding file. Saving multiple buffers with a prefix
  clears the last write message.
- In incremental search, `C-u M-y` offers a choice from the kill ring
  without changing which kill a subsequent yank uses.
- In View, `RET` honors signed counts and shows the quit hint at the
  end. The terminal cases check successive scrolls after redisplay,
  including lines with tabs and wide characters.
- An unselected split keeps its first visible character when resizing
  changes wrapping. Selecting it realigns the first row. The recordings
  exercise scrolling and resizing at 80×24, 100×30 and 200×50.
- Random session 2029520018 exposed a HEEx sentence motion that stopped
  at a missing tag name. [The regression](../tests/oracle/cases/fuzz-heex-empty-tag-edit.case)
  checks the mark saved by the next command.

### Terminal differences

The [15 reviewed terminal differences](../tests/oracle-tty/known-divergences.txt)
are unchanged. Five show Noel's own `M-x` candidates. Three key help
screens and three disabled-command prompts show Noel's documentation
and bindings. One long-message fixture uses Emacs Lisp through `M-:`.
The [terminal tests](../crates/noel-core/tests/oracle_tty.rs) replay its
message directly in Rust. The remaining three cases concern faces on
two diff screens and one Markdown autolink that Emacs parses as HTML.
Separate assertions check their text and cursor positions.

The [live comparison](testing-coverage.md#release-terminal-comparison)
ran the release editor and the pinned Emacs against the same 198 portable
screens. The headless suite checked all 278, including fixtures that
require special startup state or a scripted language server.

## A second case for every command

Every [registered command](commands.md) ran in at least two
distinct [traced cases](command-coverage.md). The 169 commands previously
seen just once gained coverage, and two recordings exercise the new
`delete-completion-window` command. Of the 556 commands, 554 returned
successfully in at least one case.

That pass added 157 batch recordings, four terminal recordings and
30 traced Rust workflows, bringing the checklist to 334 outcomes.
In particular, the new cases check what happens
after cancelling a prompt, refusing an overwrite, changing a visited
filename, undoing a language-server edit and using prefix arguments.
The [testing guide](testing-coverage.md) explains the scope of the counts.

Two exploratory cases showed behavior that could lose edits or add
unwanted text. Noel keeps the following differences under test.

- When a language-server fix extends a word, the pinned Emacs can
  clear the modified flag on redo while the file still has the old
  word. [Noel keeps the edit eligible for saving](../crates/noel-core/tests/lsp.rs).
- With a raw prefix, cloning a Markdown table column containing wide
  characters can copy part of the next cell in the pinned Emacs.
  [Noel copies just the selected cell](../crates/noel-core/tests/workflows.rs)
  and keeps point on a character boundary.

## First pass over command dispatch and interactive workflows

The first pass increased dispatch coverage from 477 to all 555 commands
registered at the time. Of these, 553 returned successfully at least
once. The checklist then covered 143 outcomes. Dispatch counts alone
cannot show how a command behaves with different arguments, modes or
window configurations.

That pass added 72 batch recordings, eight terminal recordings
and 20 additional traced Rust workflows. The tests caught differences in
Buffer Menu marks, window history, compilation and Occur navigation,
replacement across marked files, completion selection and Markdown
table editing. The terminal recordings check the highlighted candidate,
the cursor and the column alignment of wide filenames.

The [testing guide](testing-coverage.md) explains how to reproduce
the counts. Five existing `M-x` comparisons still show different command
lists. Their recorded differences now reflect the completion faces.
No new exception was added.

## HTML and HCL

The [seventeenth replay](../tests/oracle/campaign.md#html-and-hcl)
resolved the remaining HTML transposition difference. All 2,188
archived HTML sessions matched and every previous match held.
The batch suite gained 42 cases. All 1,500 fresh sessions matched,
including fixes for HTML filling and undo, TypeScript comment motion
and parenthesis feedback with a zero repeat count.

**Noel stops at the end of an unfinished block.** In all 73 missing
recordings, the HCL package used by Emacs kept searching for a
closing brace at the buffer end. Terraform inherits the same scan.
Noel matched every prefix up to the command that hung. Two headless
tests check the results on unfinished blocks and replay all 73 full
inputs with a time limit. They cannot establish a final Emacs state.

Of 153,500 archived sessions, 153,350 matched the original recordings,
77 differed and 73 lacked recordings. On recording the differences
again, 76 matched. Only MHTML redo still differed in batch mode.
The corresponding [terminal test](../tests/oracle-tty/cases/fuzz-pmj-mhtml-redo-80x24.case)
matches Emacs with redisplay between commands. Separate position
checks still found differences in malformed HTML and TypeScript.

## Bash editing

The [sixteenth replay](../tests/oracle/campaign.md#bash-editing)
resolved **all 37 saved Bash differences**. All 3,179 Bash sessions
now match, including edits to unfinished functions, conditionals,
loops, `case` arms and here documents. The batch suite gained 88
cases, including two for C# indentation. All 1,500 fresh sessions
matched. Separate probes still found differences in malformed shell
syntax, particularly when moving point or indenting a broken command.

**Filling can change here-document text.** After `cat <<$word`,
Emacs can treat a `#` on the following line as a comment marker.
As in Emacs, pressing `M-q` on [this example](../tests/oracle/cases/fuzz-sh-heredoc-fill-variable.case)
reduces four spaces between `one` and `two` to one.

All previous matches held. Of 104,500 primary sessions, 104,410
matched, 33 differed and 57 lacked recordings. Of 47,500 supplementary
sessions, 47,439 matched, 45 differed and 16 lacked recordings.
On recording the 78 differences again, 76 matched. HTML still
differs when transposing expressions in a damaged tag. The MHTML
redo case differs in batch mode and matches in the terminal.

## Protobuf, Markdown and JavaScript

The [fifteenth replay](../tests/oracle/campaign.md#protobuf-markdown-and-javascript)
gained **17 exact matches** over `eeba3ce` and retained every previous
match. Of 104,500 saved sessions, 104,410 matched, 33 differed and
57 lacked a recording. The editor gained 80 batch cases and a
terminal case. Five JavaScript and three Markdown exceptions were removed.

**Filling can change Markdown emphasis.** When two lines start
with `*`, Emacs can treat the second one as a continuation prefix
and remove it when joining the lines. Noel now does the same.
Undo restores the text.

Of the 33 differences, 32 match with the current test setup. In the
last one, MHTML redo, the terminal test matches Emacs with redisplay
between keys. Batch Emacs leaves point elsewhere. The 57 timeouts
are in HCL and Terraform. The separate supplementary set still has
37 reproducible Bash differences and one in HTML.

## MHTML, Go and Bazel

The [fourteenth replay](../tests/oracle/campaign.md#mhtml-go-and-bazel)
gained **30 exact matches** over `2cf3d98`, ten per mode. Of 104,500
saved sessions, 104,393 matched, 50 differed and 57 lacked an Emacs
recording. Every previous match held. All 3,000 fresh sessions for
these modes matched. The batch suite gained 101 cases and retired
six Go exceptions.

**Explicit `M-q` in MHTML can change what runs.** As in Emacs,
filling a paragraph can move a statement onto a JavaScript `//`
comment line. Undo restores the original lines. In Go, interactive
indentation now leaves later statements in a block where Emacs does.
The standalone indentation rules still follow gofmt.

Of the 50 differences, 30 in SQL and one in text mode depend on the
old test setup and already match in fresh recordings. The others are
Protobuf (9), Markdown (5), JavaScript (4) and MHTML (1). The MHTML
case differs only in point after redoing a comment edit.

## JSON, text and Elixir

The [thirteenth replay](../tests/oracle/campaign.md#json-text-and-elixir)
gained **48 exact matches** over `478acba` and retained every previous
match. Of 104,500 saved sessions, 104,363 matched, 80 differed and
57 lacked an Emacs recording. All 4,000 inputs from the original
review now match. The batch suite gained 99 cases and retired two
Elixir exceptions.

**Indenting an Elixir string can change its value.** As in Emacs,
splitting an ordinary string can insert spaces, and moving a heredoc's
closing delimiter changes how much leading whitespace gets stripped.
Undo restores the previous text.

All 3,000 fresh sessions matched. The changes cover JSON motion and
comments, filling and selective undo, dynamic abbreviation, incremental
search and replace, window choice and character help. Additional
probes still found differences in malformed strings and non-ASCII
character descriptions.

Thirty archived SQL differences and one text difference depend on
test setup. With the corrected harness, all 2,530 SQL sessions and
the text sequence matched in fresh recordings. The archived results
above still count the original differences. The largest other groups
then were MHTML (11), Go (10), Bazel (10) and Protobuf (9).

## Java, TypeScript and Ruby

The [twelfth replay](../tests/oracle/campaign.md#java-typescript-and-ruby)
gained **72 exact matches** over `1a4a5bb` with no previous matches lost.
Of 104,500 saved sessions, 104,315 matched, one had a reviewed difference
in an Elixir string, 127 differed and 57 lacked an Emacs recording.

All 6,055 Java, TypeScript and Ruby sessions matched, as did all 2,011
intermediate states checked in the sessions that previously differed.
The changes cover indentation in incomplete code, movement in comments
and strings, bracket diagnostics, comment editing and undo. The batch
suite gained 137 cases and retired nine exceptions.

**Ruby `M-q` can join code onto one line.** On a line containing string
interpolation, GNU Emacs can fill the paragraph even with point before
the string. Noel now follows that behavior on explicit fill. This can
change how the program parses. Undo restores the line breaks.

Separate probes found remaining differences in malformed Java and Ruby
strings and after Ruby heredocs with a comment on the opening line.
The largest groups of differences in the saved inputs are SQL (30,
affected by earlier search state), JSON (17), text (17) and Elixir (13).

## Bash, HCL and CMake

The [eleventh replay](../tests/oracle/campaign.md#bash-hcl-and-cmake)
gained **100 exact matches** over `c11833f`, with no previous matches
lost. Of 104,500 saved sessions, 104,243 matched, seven had reviewed
differences, 193 differed and 57 lacked an Emacs recording.

All 6,073 recorded Bash, HCL and CMake sessions matched, as did 992
recorded Terraform sessions. The other 73 inputs timed out in Emacs.
The changes cover shell indentation and heredoc motion, HCL block
selection, CMake arguments and comments, and the point that `M-/`
saves for undo in a region. The batch suite gained 120 cases.

Additional probes still found differences in broken shell commands,
split HCL headers and CMake comment filling. The largest remaining
groups in the saved sessions were SQL (30, affected by earlier search
state), Java (25), TypeScript (21) and Ruby (20).

## Python, Rust and MHTML

The [tenth replay](../tests/oracle/campaign.md#python-rust-and-mhtml)
gained **85 exact matches** over `8a68568`. All previous matches held.
Across 104,500 sessions, 104,143 matched, seven had reviewed
differences, 293 differed and 57 lacked an Emacs recording.

All 2,072 Python and 2,041 Rust sessions matched. Python retains
its indentation guess, handles counted backspaces and runs
`python-mark-defun` on `C-M-h`. Rust editing follows the mode's
indentation rules, retiring five exceptions. MHTML matched 2,012 of
2,028 sessions. Twelve of the remaining differences involve preserving
embedded code when filling prose. The other four concern marking
definitions and undo positions.

At the tenth replay the [command inventory](commands.md) listed 555
commands. The traced suites dispatched 477, including all 236 with
explicit global bindings.

## Lua, CSS and HTML

The [ninth replay](../tests/oracle/campaign.md#lua-css-and-html)
gained **120 exact matches** over `07d4138`. All previous matches
held. Across 104,500 saved sessions, 104,058 matched, seven had
reviewed differences, 378 differed and 57 lacked an Emacs recording.
Python and Rust accounted for 34 and 32 differences. The 30 SQL
results depend on [match data left by the test harness](../tests/oracle/campaign.md#heex-bash-and-sql).
MHTML had 29 differences.

Lua, CSS and HTML matched **all 6,063 targeted sessions**, including
3,000 new ones. The changes cover indentation in broken code,
comment editing and filling, and navigation through incomplete tags
and quoted values. The expanded regression suite retires eight
exceptions. While typing an unfinished CSS block, noel still uses
the open braces for indentation. Other probes found remaining gaps
in comment wrapping and undo positions.

## C#, JavaScript and C

The [eighth replay](../tests/oracle/campaign.md#c-javascript-and-c)
gained **130 exact matches** over `0360198` across 104,500 saved
sessions. All previous matches held. The expanded set had 99,947
matches, 496 differences and 57 missing recordings. Lua and CSS had
40 differences each, followed by HTML with 37.

With 3,000 additional sessions, the three modes matched **6,177 of
6,186** inputs. All 2,077 C# and 2,102 C sessions matched. The nine
JavaScript differences follow Noel's documented indentation choices
for top-level statements and arrow function bodies. All nine count
against the result.

The editor now uses the recovered syntax tree for interactive
indentation in all three modes. The replay also covers comment
editing, undo, preprocessor conditionals and navigation in incomplete
code. Twelve batch exceptions were retired. A separate random editing
session exposed a redisplay stall on repeated Unicode joiners. A
regression test covers wrapping and column movement through that text.

## Diff, Go and C++

The [seventh replay](../tests/oracle/campaign.md#diff-go-and-c) gained
**158 exact matches** over `53e7da0` across 104,500 saved sessions.
Every previous match held. Diff and C++ closed all 111 of their saved
differences. Go closed 41 of 51. Four text-mode cases also match, along
with two previously reviewed differences in the original 4,000.

Across the three modes and 3,000 additional sessions, **6,088 of 6,112**
matched. All 24 differences at that stage were in Go. Noel followed
gofmt for 17 indentation decisions and treated raw strings as strings
during motion in seven cases. All 24 matched in the fourteenth replay.

This round added 116 batch recordings and retired six exceptions.
The expanded set then had 99,823 matches, 620 differences and 57 missing
GNU recordings. The largest remaining groups were C# (46), JavaScript
(41), and C, CSS and Lua (40 each).

## HEEx, Bash and SQL

The [HEEx, Bash and SQL replay](../tests/oracle/campaign.md#heex-bash-and-sql)
resolved **157 of 215** differences in these modes at `bcace73`. All
1,019 saved HEEx sessions now match GNU Emacs. Bash differences fell
from 74 to 28 and SQL differences from 66 to 30. No previous match
regressed across 104,500 saved sessions.

Including 3,000 additional sessions, the three modes matched in
5,961 of 6,084 cases. Of the remaining 123 differences, 71 involve
Bash, mostly editing incomplete shell commands. In 52 SQL sessions
GNU Emacs reused search state from the batch harness. All 52 still
count as differences.

The expanded set then had 99,667 matches, 776 differences and 57 missing
GNU recordings. The largest remaining groups were Diff (64), Go (51)
and C++ (47).

## TSX, PHP and Ruby

The [TSX, PHP and Ruby replay](../tests/oracle/campaign.md#tsx-php-and-ruby)
resolved **232 of 252** differences in the three modes at `b18305b`.
All 1,034 saved TSX sessions and all 1,055 saved PHP sessions matched
GNU Emacs. Ruby differences fell from 83 to 20. UTF-8 character
classification during parsing also resolved three HTML differences,
bringing the total gain to **235 matches**.

Across the saved sessions and 3,000 additional inputs, 6,040 of 6,077
matched. Of the 37 Ruby differences, 32 came from preserving line
breaks when filling code. The other five involved comments, interpolation
and a malformed heredoc. All 37 matched in the
[twelfth replay](#java-typescript-and-ruby).

The expanded set then had 99,510 matches, 933 differences and 57 missing
GNU recordings. No previous match regressed in the 104,500 saved
sessions. The largest remaining groups were HEEx (75), Bash (74)
and SQL (66).

## GNU Make, Elixir and go.work

The [replay at `b18305b`](../tests/oracle/campaign.md#gnu-make-elixir-and-gowork)
found **326 more matches** than `8aa9773` across 104,500 saved sessions.
No previous match regressed. All 123 Makefile differences and 99
go.work differences were resolved. Elixir differences fell from 107
to 13. Six HEEx sessions and four Python sessions also now match.

Across the three target modes, 6,085 of 6,102 saved and fresh inputs
matched GNU Emacs. The remaining 17 all involve Elixir string values.
At the time Noel preserved whitespace inside string literals and the
indentation that determines how much whitespace a heredoc strips from
each line. The [thirteenth replay](#json-text-and-elixir) resolved all 17.

The expanded set had 99,275 matches, 1,168 differences and 57 missing
GNU recordings. The largest remaining groups were TSX (85), PHP (84)
and Ruby (83).

## go.mod, YAML and Dockerfile

The [replay at `8aa9773`](../tests/oracle/campaign.md#gomod-yaml-and-dockerfile)
found 450 more matches than `bc022f2` across 104,500 saved sessions.
No previous match regressed. All 3,141 saved and 3,500 fresh sessions
in these three modes matched GNU Emacs. That includes editing incomplete
Go module directives, YAML block scalars and Dockerfile continuations.

Region undo now treats commenting or uncommenting several lines as
one change. One deliberate difference protects unsaved work. When
another edit outside the region survives, noel keeps the buffer
modified so that quitting still asks whether to save.

The expanded set had 98,949 matches, 1,494 differences and 57 missing
GNU recordings. The largest remaining groups were GNU Make (123),
Elixir (107) and go.work (99).

## TOML, SQL and Markdown

The [replay at `bc022f2`](../tests/oracle/campaign.md#toml-sql-and-markdown)
checked all 104,500 saved sessions against the same GNU Emacs states.
827 more sessions matched and no previous match regressed. Differences
in TOML, SQL and Markdown fell from 895 to 71. The expanded set now
has 98,499 matches, 1,944 differences and 57 missing Emacs recordings.
The largest remaining groups are go.mod (161), YAML (142) and
Dockerfile (134).

Another 1,500 sessions in the three modes produced 1,460 matches,
39 SQL differences and one Markdown difference. The report separates
the effects of prior search state and point adjustment in folded text.

The [command inventory](commands.md) includes two new SQL statement
commands. The [traced suites](command-coverage.md) then reached 476 of
554 commands, including all 236 with explicit global bindings.

## First language-mode follow-up

The [replay at `b1ebe04`](../tests/oracle/campaign.md#language-mode-follow-up)
checked the same 104,500 inputs as the previous pass. All 12 regressions
matched GNU Emacs. Expanded-session differences fell from 5,195 to
2,771, with 57 missing Emacs recordings. HCL, Terraform, Bazel and
Protobuf accounted for 66 of the remaining differences.

The command inventory grew to 552 commands.
In Diff mode, `M-{` and `M-}` move between files. The corresponding
commands are `diff-file-prev` and `diff-file-next`.

## After adding local Dired

At `0fcda27`, the command inventory grew from 495 to 550 commands
and from 315 to 320 explicit global bindings. The [traced suites](command-coverage.md)
reached all 55 new commands and all 236 commands with global bindings.
[Release terminal checks](testing-coverage.md) matched 168 portable
screens on Linux. The [latency report](performance.md) separates frame
time from the wait for current syntax after a key.

The [extended campaign](../tests/oracle/campaign.md) resolved the 44
missing comparisons in the original review. New sessions found gaps
concentrated in language-specific editing. In the main 100,000 sessions,
5,155 of 5,181 discrepancies came from language modes. HCL, Terraform,
Bazel and Protobuf accounted for the largest groups at that point.

## Earlier checks at `d2aa9d0`

The rest of this document describes the follow-up to the [review](compatibility-review.md)
of `98114e6`, using the same [pinned GNU Emacs](../third_party/emacs-version.txt)
and Linux terminal environment.

## Protecting work

- `C-x ~` is undefined. `M-~` still clears the modified flag deliberately.
  [Save and exit tests](../crates/noel-core/tests/save_questions.rs)
  inspect the result on disk.
- [Recovery](design.md#175-auto-save) keeps private copies per session.
  `M-x recover-this-file` offers surviving versions, including older and
  legacy copies. After a crash, users can also recover a named draft or
  `*scratch*` by returning to that buffer name.
- Reads, non-Git project walks and project searches can be interrupted.
  An in-place save keeps a rollback copy until the write and sync succeed.
  This preserves links and permissions. Writes and syncs still run
  synchronously. Advisory locks coordinate cooperating writers. They
  cannot prevent another program from bypassing the lock.
- During query replacement, `C-r` and `C-w` track the source and match
  across edits. `C-M-c` returns from recursive editing. Aborting it
  cancels the replacement. Tests include multibyte edits and undo.
- Optional matching-paren feedback has a foreground time budget at every
  buffer size. A [subprocess regression](../crates/noel-core/tests/large_files.rs)
  inserts 94,099 closing braces in Scala and checks the next keystroke.
  Cancellation depends on the parser yielding.
- [Language-server text edits](../crates/noel-core/src/lsp/refactor.rs)
  are checked across all documents before mutation and grouped for undo
  per buffer. Filesystem operations retain their requested order and
  report partial progress on failure. They have no cross-file rollback.
  Stale documentation requests are discarded. Push and pull diagnostics
  have independent lifetimes.

## Editing and configuration

| Workflow | Keys and behavior |
|---|---|
| Movement and deletion | Character motion respects compositions. Forward deletion counts individual characters. Sentence kills use `M-k` and `C-x DEL`. Filling handles additional sentence endings and preserves the undo position around trailing spaces. |
| Returning to a location | `C-x C-SPC` or `C-x C-@` pops the global mark. `C-x C-n` sets a goal column. `C-x q` queries during keyboard macro playback. |
| Windows and files | `C-M-l` repositions the selected window. Meta with Home or End acts on the other window. `C-x 4 r` visits read-only in another window. `M-x make-directory` creates missing directories. |
| Narrowing | `C-x n n`, `C-x n d` and `C-x n p` restrict the buffer to a region, defun or page. `C-x n w` widens. Saves always include hidden text. |
| Search results | `M-s o` lists matches in the accessible buffer or region. `C-x p g` searches UTF-8 files on disk in the project. Both support `next-error`. |
| Registers and rectangles | `C-x SPC` toggles rectangle selection. The `C-x r` commands store text, rectangles, positions, numbers and window configurations. Frame registers use Noel's one terminal frame. |
| Configuration | Use [named keymaps](../README.md#configuration) to override or unbind keys. `C-h k` describes the effective binding and its source. `--check-config` checks for conflicts. `--health [FILE]` reports mode, grammar, query, trust and tool selection without running project commands. |

## Evidence and limits

`RUST_TEST_THREADS=3 just check` passed formatting, Clippy, the
dependency check and 765 Rust tests. The default suite leaves 37 tests
ignored. Counts exclude the child process in the Scala timeout test.
The 328 new recordings cover command sequences and screens, including
the reduced language-mode failures and follow-up edits. A reviewed
exception fixes both expected values for each differing field. Changing
an unrelated field, losing a recording or leaving a stale exception fails
the suite. The numbers below count cases, including multiple sequences
for the same behavior.

| Check | Exact matches | Reviewed differences | Other outcomes |
|---|---:|---:|---|
| [Batch cases](../tests/oracle/README.md) | 2,654 | [61](../tests/oracle/known-divergences.txt) | 0 |
| [Terminal cases](../tests/oracle-tty/README.md) | 227 | [15](../tests/oracle-tty/known-divergences.txt) | 0 |
| `just oracle-fuzz 4000 2026122000` | 3,939 | 17 | 28 withheld for width, 16 missing recordings |
| `just oracle-fuzz 500 2026128000` | 495 | 0 | 5 withheld for width |
| `just regex-fuzz 2000 2026122000` | 2,000 | 0 | 0 |

All 35 targeted batch probes from the review matched the archived GNU
results. So did the 20 trailing-whitespace fill cases, 20 controls and
all ten intermediate states of the undo and yank sequence.

At the time of the review follow-up, 40 of the original 57 generated
differences agreed. The other 17 reproduced reviewed language-mode
differences. By the [twelfth replay](#java-typescript-and-ruby), only
the Elixir string exception remained in that range. The next replay
resolved it. Generated sessions
without an expectation are counted separately from the checked-in
corpus, which requires every expectation.

The release executable matched screen text and cursor in the review's
144-case subset. The runner used 500 ms of final quiet for 140 cases
and `--final-quiet-ms 2650` for `shell-async-wrong-answer` and the three
`window-scroll-other-down` cases. Waiting longer everywhere causes three
completion hints to disappear before capture. In the 26 targeted probes,
23 matched after temporary hints cleared. The other three display Noel's
own disabled-command help. The committed terminal suite checks attributes
as well. `just oracle-startup` separately exercises both programs directly
with conventional xterm and Kitty input, paste, resize, suspend, resume
and unsaved work.

The panic fuzzer completed 2,000 sessions from seed `2026122000` and a
further 500 with `NOEL_FUZZ_NARROW=1` from seed `2026129500`. The watchdog
sent quit in 90 and 34 sessions respectively. These checks exercise
recovery from stuck commands or macros. They do not establish a worst-case
latency bound. The [redisplay test](../crates/noel-core/tests/redisplay.rs)
compares cached and fresh layouts during editing, including folds and
inlay hints.

With Rust 1.99.0, `just lsp-smoke` exercised rust-analyzer, gopls and
zls. The other 21 servers were unavailable. A server can invalidate a
hover while indexing. Noel retries once if the request is still current.
A failed signature request leaves a successful hover visible.

### Latency

These are measurements on a shared Linux host with concurrent builds.
The runs are too variable to establish a speedup or a regression relative
to the review. Several exceeded the [design budgets](design.md#23-performance-budgets).

| Measurement | Observed range |
|---|---:|
| Small Rust file launch in a PTY, three runs | 14.78–77.50 ms |
| 100 KB text, PTY keystroke p99, three runs | 0.66–13.97 ms |
| 10 MB text, PTY keystroke p99, three runs | 5.77–8.51 ms |
| 100 KB C with clangd and an explicit change flush per key, in-memory frame p99, two runs | 6.74–25.65 ms |
| 1 MB save including rollback copy and sync, p99 across 20 saves per run | 1.88–5.81 ms |
| Quit during a simulated 50 ms blocked read, p99 across 10 trials per run | 7.97–14.85 ms |

Eight frame workloads exceeded their budgets in `just bench`, including
closing parentheses in large Rust, Go and TSX files. The benchmarks
report overruns by default.

In the workspace benchmark, 118 of 500 edits in a 2 MB Rust file
left parsing pending. For those edits the tree caught up in 21.68 ms
at p50 and 181.11 ms at p99. This measures time until syntax is current,
which can be much longer than the time to draw a frame. In a concurrent
test run the deep CMake highlighting test took 5.05 seconds against a
five-second limit. The isolated test and the repeat workspace check
passed with the same limit.

Use `just bench-tty` to measure process launch, terminal round trips and
resident memory. For the frame and storage workloads, set `NOEL_BENCH_LSP`
to a clangd executable and run `cargo bench -p noel-tty --bench latency`.
Include `NOEL_BENCH_STRICT=1` to fail on over-budget measurements.

### Scope

Noel runs without Emacs or an Elisp runtime. The comparison harnesses
use the pinned Emacs. The executable retains native Tree-sitter parsers
and scanners. Noel uses one terminal frame, UTF-8 files, TOML configuration
and its own help. Stock startup menus, the full Emacs command set, Dired,
bookmarks, package loading, bidirectional editing and a GUI were outside
`d2aa9d0`. [Local Dired](design.md#176-dired) was added later.
This validation used Linux pseudo-terminals. It does not
cover macOS or every terminal emulator and multiplexer.
