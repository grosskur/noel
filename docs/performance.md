# Keystroke latency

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
  trace includes flushing edits to clangd. Server initialization is
  outside key latency, and no wait for a diagnostic reply is imposed.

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
