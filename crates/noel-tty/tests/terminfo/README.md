These small compiled entries test extended capability names without
depending on the host's terminfo database. `plain` has none, `smulx` has
the string capability `Smulx`, and `su` has the boolean capability `Su`.

Regenerate with `tic -x -o OUTPUT entries.ti`, using an existing absolute
directory for `OUTPUT`, then copy each
`OUTPUT/n/noel-NAME` (or `OUTPUT/6e/noel-NAME` on macOS) to `NAME.bin`.
