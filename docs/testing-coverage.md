# Testing Emacs compatibility

noel is compared with the "oracle", an Emacs built from
[the pinned commit](../third_party/emacs-version.txt). The expected results
are committed, so `cargo test` and `just check` run without Emacs.

| Check | What it compares | Update or run with |
|---|---|---|
| [Batch cases](../tests/oracle/README.md) | Buffer text, point, mark, kill ring and echo-area messages | `just oracle` |
| [Terminal cases](../tests/oracle-tty/README.md) | The full screen in a pseudo-terminal | `just oracle-tty` |
| Specialized recordings | Regexp search, compilation errors and highlighting | `just regex-oracle`, `just compile-oracle`, `just highlight-dumps` |
| Differential fuzzing | Random keys typed live in both editors | `just oracle-fuzz` |

`just install-emacs` builds the pinned Emacs, which all of these commands
need. `just command-inventory` also uses it, to refresh the
[command list](commands.md). The [extended campaign](../tests/oracle/campaign.md)
records fuzzing results by language and workflow, and design
[§24](design.md#24-testing) has the details.

Use the [coverage report](command-coverage.md) to find commands that need a
test. Its first table counts distinct commands and cases. The last table
links specific behaviors to checks of their outcomes. A command can
return successfully with the wrong result or signal an error exactly
as intended.

## Release terminal comparison

`just release-pty` runs the release editor's stock startup tests, then drives
`target/release/noel` in fresh pseudo-terminals. The driver opens real files,
types the case's keys, decodes the output and checks each screen against the
[recordings](../tests/oracle-tty/cases) from the pinned Emacs. It checks the
text, cursor and recorded display attributes, including mode lines, prompts,
selection and search highlights. It uses the terminal oracle's existing
normalization for varying fields. The [Noel workflow](../.github/workflows/noel.yml)
runs the same commands on Linux on pushes and pull requests, alongside
workspace formatting, lint, layering and test checks on Linux and macOS.
Neither run requires Emacs or writes recordings.

`just release-pty-live` adds `just oracle-startup`, then checks the same
portable cases with the pinned Emacs in a PTY. It verifies the Emacs revision
against [the pin](../third_party/emacs-version.txt). Both binaries must match
the same files. The startup comparison uses unmodified `emacs -nw -Q` and
covers xterm and Kitty input, multiline paste, resizing, saving and resuming
after suspension. The recorded cases use the terminal oracle harness.

The portable run selects plain-text initial files that the executable can
open with `+LINE:COL`. It reports exclusions for forced modes, settings,
initial marks, scripted language servers, other initial buffers and reviewed
[differences](../tests/oracle-tty/known-divergences.txt). The headless
terminal suite still checks those cases. The [capture delays](../tests/oracle-tty/release-settle-ms.json)
allow specific transient messages to clear before the final frame. Other
cases deliberately check a transient message. A discrepancy fails the run
without resampling.

To retain the raw bytes from a failure, run the comparison with `--raw`.

```sh
cargo run --locked -p noel-oracle --bin oracle-tty -- \
    --portable --program target/release/noel --raw target/coverage-work/pty -j 4
```

## Longer editing sessions

The `session-*` recordings check the effects of earlier commands after
switching files or windows, cancelling a prompt, or undoing a saved
change. Some sessions end while a prompt is open. Check the current
buffer and all files on disk when reviewing a batch recording. Check
the cursor, highlights and mode lines in both views for a terminal
recording. Each session needs a [checklist entry](#behavioral-checks).

The [recovery tests](../crates/noel-core/src/files/recovery.rs) restart
the headless editor on the same state directory. They verify the draft
that remains after saving another buffer, including when both buffers
visit the same file. The [language server tests](../crates/noel-core/tests/lsp.rs)
check both sides of a failed edit and a successful retry.

For a randomized comparison with the pinned Emacs, run

```sh
NOEL_FUZZ_PROFILE=sessions just oracle-fuzz 2500 2029720000
```

The [sessions profile](../tests/oracle/README.md#random-cases) varies the
steps of a three-file handoff. Its archive includes the input and both
final states for each seed. The regular test suite also runs 32 seeds
without Emacs and checks that the editor saved the log and returned to
the intended buffer. This catches a prompt consuming later keys even
if both editors agreed.

## Dispatch coverage

`just command-coverage` runs all recorded batch cases, all recorded terminal
cases and the [intermediate workflow checks](../crates/noel-core/tests/workflows.rs).
It also traces selected tests for Dired, Apropos, formatting, language
servers, processes, shell prompts, query reloading, recovery and disabled
commands. Each workflow links to the Rust file that started its trace.
The recipe clears case filters and requires complete traces before it
regenerates [the report](command-coverage.md). The debug editor runs the
tests. The command names and explicit global bindings come
from the same registry as [the release inventory](commands.md).

The opt-in [trace](../crates/noel-core/src/testing/command_trace.rs) counts
commands at dispatch, including commands invoked through `M-x`, macros and
recursive minibuffers. A case contributes at most once to the case count for
a given command, even when the macro repeats. The reports include cases
with reviewed differences. Helpers called directly, keys rejected before
dispatch and other test suites fall outside these counts. Aliases count
under their resolved command name. The editor's ordinary release build
omits tracing.

The report lists commands dispatched in only one case and commands that
returned successfully in only one case. A second case that ends in an
error can improve the dispatch count while leaving the return count
unchanged. For a second success, vary an argument or state and check
the effect. For instance, a prefix to `M-RET` leaves the selected
filename editable. Repeating the command within that case still counts
as one case. A read-only check can stop a command before dispatch, so
the formatting workflow also retries in a writable buffer and verifies
undo.

The recipe also writes `target/coverage-work/dispatch.json`. Each key names
a suite and case. Its value maps command names to pairs of counts, successful
returns first and all other returns second. The latter include quit and
unwinding from a prompt captured while still open. The raw data includes
test-only and dynamically defined commands. For example, to find every case
that exercised `exit-recursive-edit` with `jq` installed, run

```sh
jq -r 'to_entries[] | select(.value["exit-recursive-edit"]) | .key' \
    target/coverage-work/dispatch.json
```

## Behavioral checks

The [checklist](../crates/noel-core/tests/support/behaviors.tsv) records each
outcome, its test and the commands that must run in that test. The reporter
checks these links and rejects a witness with a reviewed oracle difference.
The tests themselves establish the outcome. Some behaviors, such as inline
hints supplied by a language server, need no dispatched command.

For a new workflow, record its final text and disk state with
`just oracle 'workflow-*'` or its screen with `just oracle-tty 'workflow-*'`.
Use a headless assertion for intermediate states such as the lifetime of
minibuffer windows or the contents of two independent undo histories. Add a
tab-separated checklist row naming the test, the relevant commands separated
by spaces and the observed result. Prefix a command with `+` to require a
successful return in that case. For example, `+dired-do-delete` checks
that the command returned, while the recording checks which files remain.
Use the bare command name when testing errors, quits or open prompts.

To use a test from a different suite, start a `CommandTrace` in the
test under `#[cfg(debug_assertions)]` and
include the suite in the [recipe](../justfile). Rerun `just command-coverage`
and inspect the changes to the report. The checklist is intentionally
selective. Its size does not measure the proportion of Emacs implemented.
