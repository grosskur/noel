;; Highlight queries for gomod, vendored by `just sync-queries`.
;; noel's edits are in highlights.patch next to this file.

;; From the grammar vendored in crates/noel-syntax/grammars/gomod, queries/highlights.scm.

[
  "require"
  "replace"
  "go"
  "toolchain"
  "exclude"
  "retract"
  "module"
  "tool"
  "ignore"
  "godebug"
] @keyword

"=>" @operator

(comment) @comment

[
(version)
(go_version)
] @string

(godebug_key) @property
(godebug_value) @string
