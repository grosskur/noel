# Terminal performance and keystroke latency

## Typing while the language server formats

Run `NOEL_BENCH_LSP=/opt/llvm-21/bin/clangd taskset -c 4-7 just bench-compare 488f115 7`.
Both builds use the same driver. The live C trace now reports two
measurements for each of its 405 keys, including 20 Returns.

* **100 KB C, first frame** ends when the renderer encodes the first
  grid displayed after the key. If clangd is still working, the grid
  shows the local indentation.
* **100 KB C with live server** keeps the original endpoint. Noel has
  applied the formatting reply, encoded the final grid and queued
  any further document changes. Both measurements enforce 2 ms p99.

These are medians of seven alternating release pairs on Linux,
AMD Ryzen 7 PRO 8845HS, CPUs 4–7. CPU time covers the command thread.

| Endpoint | Wall p50 (ms), before → after | Wall p99 (ms), before → after | CPU p99 (ms), before → after |
|---|---:|---:|---:|
| First frame | 0.46 → 0.25 | 2.62 → 1.41 | 1.50 → 0.85 |
| Complete command | 0.51 → 0.28 | 2.66 → 2.31 | 1.55 → 1.17 |

The first frame met its target. **The full comparison still fails**
because completion with clangd took 2.31 ms at p99. The other 16
measurements passed.

In 60 instrumented Returns, the median wait for the formatting reply
was 1.28 ms. A key can now reach the screen while the server works.
Noel gives a fast reply 500 µs from the key to avoid an extra frame.
The next command still waits for formatting to finish or be canceled.
An intermediate frame moves the syntax trees to their new coordinates
without starting another parse of text that the server may replace.

In a release pseudo-terminal session with a scripted 450 ms reply,
the typed semicolon appeared in 0.76 ms and the formatted line in
451 ms. In a second session `C-g` canceled the request. Saving after
the late reply preserved the typed semicolon and subsequent input
without applying the canceled edit.

For large C and C++ files with many top-level nodes, ordinary redisplay
can start a worker immediately. Applying this shortcut during electric
indentation also changed whitespace in three of 108 probes. Keeping
the command's foreground parse budget preserved the previous release's
results on all 108. These probes cover 18 edits in each language with
no extra text, 3,000 trailing declarations or 3,000 trailing comments.

## Incremental syntax and embedded languages

Run `just bench-trees` to measure a release build on a headless 100 × 30
grid. Each workload runs in a fresh process. The test checks point,
inserted text, scroll direction and final contents. It times command
execution and redisplay separately and together, excluding startup,
terminal encoding and PTY transport. Each run warms up with 10 keys
then times 100. The reported p99 is the last of those 100 sorted times,
so individual stalls matter. Linux peak RSS covers the whole process,
including setup.

The Markdown cases put [ring.rs](../tests/highlight/samples/ring.rs)
in a fence, using one copy for the small example and 23 copies for
the 99 KB example. Each control substitutes an unrecognized tag of
the same length. Typing alternates insertion of `x` and Backspace at
the start of the introductory paragraph or just before `MAX_CAPACITY`.
Scrolling alternates `C-v` and `M-v`. The 100 KB JavaScript cases edit
a function name, a JSDoc comment and an SQL template literal.

### December 21, 2026 measurement

The [same driver](../crates/noel-tty/tests/tree_latency.rs) was linked
against release builds of Noel before (`869a5fd`) and after the syntax
changes, before tuning the worker count below. The table gives medians
of three alternating pairs on Linux, AMD Ryzen 7 PRO 8845HS, CPUs 4–7,
on a shared host. Times are microseconds per key through grid redisplay.

| Workload | p50 (µs), before → after | p99 (µs), before → after | Peak MiB, before → after |
|---|---:|---:|---:|
| unknown-above-small | 179 → 92 | 248 → 218 | 13.9 → 14.1 |
| rust-above-small | 676 → 135 | 791 → 209 | 16.6 → 16.6 |
| unknown-above | 4,044 → 97 | 6,424 → 154 | 25.8 → 24.6 |
| rust-above | 14,542 → 129 | 18,720 → 195 | 27.3 → 29.8 |
| unknown-inside | 18,122 → 91 | 24,964 → 133 | 25.7 → 20.0 |
| rust-inside | 29,302 → 286 | 36,354 → 431 | 27.3 → 25.8 |
| unknown-scroll | 3,523 → 156 | 5,753 → 200 | 20.9 → 19.8 |
| rust-scroll | 12,378 → 213 | 15,306 → 270 | 26.0 → 25.9 |
| js-host | 371 → 271 | 509 → 443 | 25.3 → 25.2 |
| js-doc | 351 → 250 | 933 → 494 | 25.1 → 25.1 |
| js-sql | 347 → 314 | 615 → 480 | 25.1 → 24.9 |

For the large Rust fence, typing above it fell from 14.54 ms to
0.13 ms per key at the median, with a 2.5 MiB increase in peak
resident memory. The unrecognized tag also improved. Markdown used to
walk the punctuation inside the fence while looking for inline text
and HTML. The host now skips that work. Letter edits within a fenced
word can also bypass reparsing the block grammar. The embedded tree
still receives each edit. The result for this particular workload
does not predict the cost of changing a fence delimiter or pasting a
large block.

### Sizing the parser pool

The [general comparison](#reproduce-a-comparison) used the same CPUs,
base revision and clangd 21.1.8. Five alternating pairs flagged wall
p99 regressions when typing `)` in 100 KB TSX (0.61 → 0.93 ms) and
2 MB Rust (1.83 → 2.27 ms). Neither repeated in seven more pairs with
the same binaries (0.53 → 0.54 ms and 2.07 → 1.85 ms respectively).
In the second run, 15 of 16 workloads passed both checks.

With three parser workers started on first use, live C editing exceeded
the 2 ms budget in both runs. Wall p99 went from 2.88 to 3.70 ms in
five pairs and 2.89 to 3.56 ms in seven. In the latter run command-thread
CPU p99 fell from 1.59 to 1.50 ms.

Three experiments used nine alternating pairs apiece with
`NOEL_BENCH_WORKLOADS_ONLY=1`. The full pool increased live C wall p99
from 2.74 to 3.15 ms against the base revision. Keeping both new caches
and changing only the parser scheduling gave 2.66 ms for the previous
thread per parse and 2.91 ms for the pool. Starting just one persistent
worker gave 2.74 ms against 2.83 ms on the base revision. The editor
now starts one worker and adds others when multiple buffers have ready
work. This trace edits one buffer at a time.

**Final comparison against `869a5fd`.** With the pool growing on demand,
seven alternating pairs passed both checks on 15 of 16 workloads.
No workload crossed the regression threshold. Live C wall p99 improved
from 2.81 to 2.64 ms and CPU p99 went from 1.57 to 1.59 ms. The
comparison failed because live C still exceeded the 2 ms wall budget.
Typing `)` in 100 KB TSX took 0.48 ms at p99 against 0.55 ms before.
For 2 MB Rust the same edit went from 2.18 to 1.91 ms.

Nine additional pairs with `NOEL_BENCH_WORKLOADS_ONLY=1` put live C
at 2.89 → 2.86 ms. The improvement is small compared with the variation
between runs. A final `just bench-trees` run measured medians of
125 µs above the large Rust fence, 268 µs inside and 206 µs scrolling.
All four real-terminal fixtures passed `NOEL_BENCH_STRICT=1 just bench-tty`.

The [layer tests](../crates/noel-syntax/src/layers.rs) compare node
positions and faces with cold parses. The [item tests](../crates/noel-syntax/src/items.rs)
check how much text is queried again after edits and scrolling.
[Worker tests](../crates/noel-syntax/src/parse/pool.rs) control job
order with gates to test the concurrency bound, priority changes,
cancellation and progress during continuous editing.

## Comparing terminal editors

Run `just bench-editors` with the [pinned Emacs](design.md#4-reference-material)
and `hx` installed. Set `NOEL_BENCH_HELIX` to override the Helix path.
The default is three rounds. Choose a positive odd number and optionally
include a second release build of Noel for a before-and-after comparison.

```sh
just bench-editors 5
NOEL_BENCH_BASE=/absolute/path/to/older/noel just bench-editors 5
```

The Rust driver rotates the launch order each round. Each process gets
a fresh home, an 80 × 24 xterm-like PTY and an identical file. Noel
and Emacs start with `-nw -Q`. Helix uses its shipped runtime and defaults.
The clock starts before spawning the process and stops when the terminal
emulator shows the filename, first character and expected cursor.
Entering Helix insert mode and moving to the edit site are untimed.

Each timed key inserts `x` or backspaces over it. The driver waits for
the changed cell and cursor position before sending the next key. After
the last key, it inserts a marker, saves, exits and verifies the entire
file byte for byte. Each column is the median of the per-session results.
There are 200 keys per session except for the 10 MB single line, where
20 keys make p99 the maximum. Linux memory figures are the editor's
`VmRSS` at the first frame and `VmHWM` through the last key, before saving.
They include shared pages. On platforms without these readings the
driver prints a dash.

### December 21, 2026

Five rounds on Linux x86-64, AMD Ryzen 7 PRO 8845HS, CPUs 4–7, warm
filesystem caches. The comparison used a Noel release build, GNU Emacs
32.0.50 (`2f9a4fdea39a`), Helix 25.07.1 (`a05c151b`) and a second Noel
release built from `203d34c`. No Rust language server was on the PTY
sessions' PATH. These measurements include local PTY transport and
terminal parsing. They exclude physical display refresh.

| Fixture | Editor | Open (ms) | Key p50 (µs) | Key p99 (µs) | RSS (MiB) | Peak (MiB) |
|---|---|---:|---:|---:|---:|---:|
| Tiny Rust | Noel | 13.98 | 46.1 | 82.2 | 13.12 | 13.80 |
| Tiny Rust | Emacs | 35.57 | 84.2 | 245.7 | 25.77 | 25.90 |
| Tiny Rust | Helix | 52.19 | 68.9 | 134.9 | 19.94 | 20.13 |
| 1 KB text | Noel | 3.66 | 88.2 | 182.8 | 9.95 | 10.20 |
| 1 KB text | Emacs | 25.49 | 222.8 | 567.1 | 23.32 | 23.38 |
| 1 KB text | Helix | 13.84 | 128.9 | 166.4 | 16.64 | 16.72 |
| 100 KB text | Noel | 4.15 | 88.8 | 214.1 | 10.21 | 10.46 |
| 100 KB text | Emacs | 26.48 | 225.4 | 508.8 | 23.46 | 23.51 |
| 100 KB text | Helix | 13.63 | 131.6 | 259.1 | 16.62 | 16.71 |
| 100 KB Rust | Noel | 23.85 | 276.4 | 586.6 | 17.10 | 17.66 |
| 100 KB Rust | Emacs | 36.10 | 194.0 | 511.9 | 25.96 | 26.09 |
| 100 KB Rust | Helix | 128.71 | 14,545.0 | 16,937.1 | 26.53 | 26.73 |
| 10 MB LF | Noel | 13.06 | 87.7 | 192.4 | 20.59 | 29.48 |
| 10 MB LF | Emacs | 41.22 | 223.9 | 572.0 | 32.95 | 33.00 |
| 10 MB LF | Helix | 22.19 | 132.3 | 187.5 | 27.52 | 27.64 |
| 10 MB CRLF | Noel | 20.06 | 89.0 | 201.4 | 20.33 | 29.41 |
| 10 MB CRLF | Emacs | 45.90 | 222.8 | 470.2 | 32.91 | 32.97 |
| 10 MB CRLF | Helix | 21.50 | 133.9 | 268.1 | 27.59 | 27.72 |
| 10 MB single line | Noel | 19.77 | 232.4 | 460.9 | 20.64 | 29.28 |
| 10 MB single line | Emacs | 68.33 | 335.8 | 535.1 | 32.93 | 32.96 |
| 10 MB single line | Helix | 517.19 | 988,338.7 | 996,222.4 | 27.50 | 28.82 |

The Rust files exercise each editor's default mode and highlighting.
The tiny example edits the name in `fn main() {}`. The larger one
repeats [ring.rs](../tests/highlight/samples/ring.rs) and edits the
first documentation comment. A pilot that inserted before the leading
`fn` of repeated declarations invalidated a keyword on every insertion.
That measured a different parsing workload and is excluded here.
Results for a single very long line also depend heavily on how an editor
lays out and wraps text. They say little about ordinary source files.

### Opening files in Noel

The decoder now takes ownership of the read buffer for valid UTF-8
and searches for line feeds when checking line endings. This avoids
a full copy before constructing the rope. For CRLF input it also
removes one of the buffers held during normalization. The table
compares the two Noel builds from the same rounds.

| Fixture | Open (ms), before → after | Peak (MiB), before → after |
|---|---:|---:|
| Tiny Rust | 13.98 → 13.98 | 13.54 → 13.80 |
| 1 KB text | 3.48 → 3.66 | 10.15 → 10.20 |
| 100 KB text | 3.55 → 4.15 | 10.34 → 10.46 |
| 100 KB Rust | 23.47 → 23.85 | 17.54 → 17.66 |
| 10 MB LF | 15.34 → 13.06 | 29.33 → 29.48 |
| 10 MB CRLF | 23.56 → 20.06 | 37.37 → 29.41 |
| 10 MB single line | 24.22 → 19.77 | 29.25 → 29.28 |

In a follow-up with just the two Noel builds, 31 alternating pairs
confirmed faster opening on the large inputs. The respective medians
were 15.40 → 13.57 ms, 23.10 → 20.46 ms and 23.80 → 20.31 ms.
Peak memory for CRLF went from 37.28 to 29.06 MiB. The smaller files
varied by at most 0.12 ms between builds in that run. In particular,
the 0.60 ms increase for 100 KB text above did not repeat.

### Live C editing and syntax benchmarks

Five alternating pairs of the [headless comparison](#reproduce-a-comparison)
against `203d34c` met the wall-time budget on **15 of 16 workloads**.
C with clangd 21.1.8 remained over the 2 ms target. Median wall p99
went from 2.64 to 2.62 ms and command-thread CPU p99 from 1.57 to
1.61 ms. This comparison failed the wall-time check.

On a formatting trigger, Noel now sends all pending edits and then the
formatting request before requesting background diagnostics, semantic
tokens and hints. It also borrows the server capabilities and token
legend during lookup. In nine further alternating pairs using
`NOEL_BENCH_WORKLOADS_ONLY=1`, live C wall p99 improved in eight pairs
and its median went from 2.94 to 2.53 ms. CPU p99 went from 1.60 to
1.57 ms. The small effect in the full comparison and the variation
between runs make the exact gain uncertain.

To isolate the remaining delay, a diagnostic build timed command
execution, redisplay, terminal encoding and the final change flush
separately. In each of seven runs, **Return accounted for the five
slowest frames**. Across 140 Returns the median frame took 2.33 ms,
including 1.78 ms in the command and 0.41 ms in redisplay. Other keys
had a median of 0.53 ms. In seven alternating runs ignoring only
`documentOnTypeFormattingProvider`, median frame p99 fell from 2.76
to 1.56 ms. Those runs omit a user-visible feature. Noel keeps
synchronous formatting enabled and the 2 ms target still applies.

Both releases use the same TSX fixture. The original highlight sample
contained two lines that the pinned Emacs reindents when a closing
parenthesis is retyped. A benchmark requiring unchanged text must
start from that indentation. The [oracle case](../tests/oracle/cases/indent-tsx-chain-closer.case)
records the alignment, and a headless test checks all 69 closing
parentheses in the benchmark sample. The four-byte change affects which
positions the benchmark samples in repeated copies. Compare the paired
builds directly when evaluating TSX timings against older results.

## Reproduce a comparison

Use an otherwise idle host. The default command compares the working
tree with `d2aa9d0` using three runs of each binary. Supply a Git
revision and a positive odd number of runs to change them. Set
`NOEL_BENCH_LSP` to include the live C server.

```sh
just bench-compare
NOEL_BENCH_LSP=/opt/llvm-21/bin/clangd just bench-compare d2aa9d0 5
```

The recipe uses Git, tar, jq and the project toolchain. It extracts the
baseline under `target/current-perf`, builds both versions with
`cargo build --locked --release` in separate target directories, and
alternates execution order. It uses the working tree's benchmark and
sample files on both sides. The revision must support those benchmark
APIs. The temporary checkout is removed on exit. The reference build
cache stays under `target/current-perf/reference`.

Each row reports the median of each run's p50 and p99, in milliseconds.
The check fails for any of the following.

* The candidate's median wall p99 exceeds the [design budget](design.md#23-performance-budgets)
  of 2 ms for 100 KB or 8 ms for the larger files.
* Median p99 grows by more than both 15% and 0.10 ms, even within budget.
  The absolute floor avoids reporting tiny changes in fast operations.
* A benchmark exits unsuccessfully, changes the text when retyping
  brackets, or produces mismatched workloads, budgets or sample counts.

On a shared host, `NOEL_BENCH_CLOCK=cpu just bench-compare` checks the
command thread's CPU p99 instead. The output still flags wall-time
misses. CPU time excludes scheduler delays, blocking, parser workers
and the language server. A passing CPU check alone cannot establish
interactive latency.

## What is timed

The headless workload measures one input event through command
execution, redisplay on a 100 × 30 grid and encoding the terminal
update into memory. Initial opening and any extra wait for the first
highlighted frame are separate. Use `just bench-tty` for the real
process and pseudo-terminal. Filesystem benchmarks are run separately
with `cargo bench -p noel-tty --bench latency`. Keeping them out of
cross-revision runs avoids hanging old versions on a stalled FIFO.

* The ordinary typing trace has 405 events, including insertion,
  movement, deletion, kill, yank and scrolling. Cursor motion has 180
  events. The single long line has only 16, so its p99 is the maximum.
* Bracket tests time the closing parenthesis at 120 positions in each
  sample, excluding the preceding jump and deletion. They assert point
  and byte count throughout and compare the final text with the source.
* The malformed Rust and live C workloads report the time until a
  pending syntax tree becomes current separately from frame latency.
  They wait for that tree before the next key. The other syntax traces
  allow the next key to arrive while parsing continues.
* The process and live C workloads pause 1 ms between keys. The live
  trace reports [first display and completion](#typing-while-the-language-server-formats)
  separately. Server initialization is outside key latency, and no wait
  for a diagnostic reply is imposed.

## Findings

Linux `perf` samples attributed substantial foreground time to incremental
parsing, laying out visible glyphs, finding terminal colors and hashing
rows. The worst Go bracket stalls included repeated walks over many
unrelated siblings while finding the node at point. In C, a query for
one visible screen visited the rest of a wide translation unit.

The editor now reuses layout rows within the same frame when scrolling
did not invalidate them. It keeps single-cell glyphs inline, fast-paths
ASCII cluster boundaries, caches terminal palette lookups and skips
scroll detection when fewer than four consecutive rows changed.
Wide syntax trees use indexed child lookup. Built-in C and C++ queries
start at visible top-level items, with tests comparing their results to
a whole-tree query.

After edits the foreground parser has a shorter time slice in the
affected modes. A worker can resume a suspended parse on the same rope
snapshot. While it runs the displayed tree tracks byte positions but
can have stale syntax. Delimiter feedback can parse the surrounding
declaration in isolation. Indentation keeps the existing whitespace
when that local context is unreliable.

## Three-way release comparison

The optimized build met **14 of 16 wall-time budgets**, up from 4 at
`d2aa9d0` and 5 at `98114e6`. Every row's median wall p99 fell. Two
remained over budget on this host. Retyping `)` in 2 MB of Rust took
8.75 ms against 8 ms, and live C editing took 6.80 ms against 2 ms.
All 16 command-thread CPU p99s were within budget.

The December 20, 2026 run used an AMD Ryzen 7 PRO 8845HS, Linux
x86-64, rustc 1.99.0, clangd 21.1.8 and CPU affinity 4–7. The two
baselines were clean snapshots. The optimized build applied only the
performance changes to a copy of `d2aa9d0` to isolate them from
concurrent feature work. All three builds used the same harness, sample
files, release flags and locked dependencies. The temporary snapshots
used distinct package version suffixes to prevent Cargo from reusing
local artifacts across revisions.

The three rounds rotated the order A, B, C then B, C, A then C, A, B.
A was `98114e6`, B was `d2aa9d0` and C was the optimized build.
All nine runs completed all rows with the bracket checks intact.
These are controlled comparisons on a **shared** machine. One-minute
load averages fell from 37 to 25 on 16 logical CPUs. Scheduling delays
and real server activity contribute to the wall-time tails. Small
differences between individual measurements are inconclusive.

Each cell gives **wall p50 / wall p99 / command-thread CPU p99** in ms.
The three values are independent medians across runs. Each p99 is
computed from individual frames before taking that median. Separate
clock reads and rounding can account for differences of 0.01 ms.

| Workload | A · `98114e6` | B · `d2aa9d0` | C · optimized |
|---|---:|---:|---:|
| 100 KB file | 0.63 / 1.30 / 1.07 | 0.64 / 1.54 / 1.14 | 0.18 / 0.47 / 0.47 |
| 10 MB file | 0.51 / 1.67 / 1.32 | 0.67 / 1.62 / 1.32 | 0.17 / 0.51 / 0.50 |
| one 10 MB line | 2.45 / 5.34 / 5.34 | 2.51 / 5.67 / 4.86 | 0.64 / 1.62 / 1.51 |
| 100 KB Rust file, highlighted | 1.63 / 4.34 / 2.78 | 1.58 / 3.51 / 3.04 | 0.25 / 0.95 / 0.76 |
| 100 KB Rust, typing `)` | 2.00 / 2.82 / 2.83 | 1.92 / 2.56 / 2.56 | 0.96 / 1.85 / 1.49 |
| 100 KB Go, typing `)` | 2.14 / 3.02 / 2.79 | 1.97 / 2.89 / 2.89 | 0.73 / 1.79 / 1.61 |
| 100 KB TSX, typing `)` | 1.63 / 2.02 / 2.02 | 1.75 / 2.26 / 2.23 | 0.77 / 1.50 / 1.04 |
| 2 MB Rust file, highlighted | 1.01 / 8.75 / 5.93 | 1.02 / 8.52 / 6.00 | 0.20 / 2.64 / 2.56 |
| 2 MB Rust, typing `)` | 3.17 / 12.06 / 8.40 | 3.36 / 11.51 / 8.44 | 0.99 / **8.75** / 3.86 |
| 2 MB Go, typing `)` | 2.50 / 12.94 / 9.01 | 2.63 / 15.91 / 9.61 | 0.56 / 7.95 / 5.01 |
| 2 MB TSX, typing `)` | 3.08 / 13.73 / 8.17 | 7.49 / 15.27 / 8.69 | 0.68 / 7.37 / 2.87 |
| 100 KB Rust file, cursor motion | 1.16 / 3.94 / 2.10 | 1.15 / 3.03 / 1.34 | 0.17 / 0.23 / 0.21 |
| 100 KB malformed Rust | 1.01 / 3.39 / 3.33 | 1.00 / 5.82 / 3.49 | 0.32 / 1.89 / 0.94 |
| 100 KB, 256 open files | 0.67 / 1.40 / 1.12 | 0.67 / 1.60 / 1.12 | 0.20 / 0.54 / 0.52 |
| 100 KB with process output | 0.72 / 1.92 / 1.22 | 0.78 / 2.84 / 1.21 | 0.25 / 0.68 / 0.50 |
| 100 KB C with clangd | 3.86 / 12.05 / 7.45 | 3.99 / 11.04 / 7.48 | 0.85 / **6.80** / 1.70 |

Shorter input latency moves some work beyond the frame. In the optimized
build the malformed Rust workload had a median 139 pending trees out
of 405 frames and the C workload had 300. For those events, p99 time
from the key to a fully current tree was 5.72 ms and 7.94 ms respectively.
Both original builds finished this work within every measured frame.
These figures matter when judging how soon highlighting and structural
commands see updated syntax.

### Working-tree verification

An additional run exercised the comparison recipe against the working
tree including concurrent feature changes. It used three alternating
pairs with `d2aa9d0`, the same clangd, `NOEL_BENCH_CLOCK=cpu` and
no CPU affinity restriction. Workspace validation ran concurrently.
One-minute load averages were about 50–56. All 16 CPU p99 checks
passed and all 16 wall p99s improved, but the recipe flagged **12
wall-time misses**. Live C editing, for example, measured 1.71 ms CPU
p99 and 19.90 ms wall p99. Repeat the default wall-time check on an
idle machine before claiming the interactive budgets are met.

### Integrated release

After the editing and Dired fixes, two more comparisons used the
rebuilt release benchmark and the cached `d2aa9d0` reference from the
recipe. Both included clangd and enforced wall p99.

With affinity 4–7 and three alternating pairs, 15 of 16 workloads met
budget. Typing `)` in 2 MB of Rust and Go took 3.00 and 3.37 ms.
C with clangd took 4.38 ms against the 2 ms budget, down from 6.36 ms.
Its command-thread CPU p99 was 1.43 ms. The test failed on that one
wall-time miss. The one-minute load average fell from 15.5 to 11.7.

With all CPUs available after workspace validation, five alternating
pairs improved wall p99 for every workload. The one-minute load average
fell from 8.75 to 6.96. **15 of 16 passed**. Live C editing was again
the only failure. It met the CPU target at 1.48 ms. The wall target
remains 2 ms. These selected results are medians of per-run wall p99.

| Workload | `d2aa9d0` | Integrated release | Budget |
|---|---:|---:|---:|
| 100 KB Rust, highlighted | 1.60 ms | 0.56 ms | 2 ms |
| 100 KB Rust, typing `)` | 1.82 ms | 0.98 ms | 2 ms |
| 2 MB Rust, typing `)` | 6.43 ms | 2.19 ms | 8 ms |
| 2 MB Go, typing `)` | 5.98 ms | 2.66 ms | 8 ms |
| 2 MB TSX, typing `)` | 6.61 ms | 1.67 ms | 8 ms |
| 100 KB C with clangd | 6.31 ms | **3.00 ms** | 2 ms |

### Correctness checks

During earlier exploratory runs, `98114e6` occasionally changed the
text while retyping a bracket, especially when the first parse ran long.
The comparison now waits for the first highlighted frame and fails if
any subsequent bracket edit changes the text. Never use timings from
failed rows as evidence of a speedup.
