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
