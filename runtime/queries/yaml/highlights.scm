;; Highlight queries for yaml, vendored by `just sync-queries`.
;; gmacs's edits are in highlights.patch next to this file.

;; From tree-sitter-yaml 0.7.2, queries/highlights.scm.

(boolean_scalar) @boolean

(null_scalar) @constant.builtin

; gmacs: as in yaml-mode, plain scalars have no face, and the YAML 1.1
; booleans are constants.
[
  (double_quote_scalar)
  (single_quote_scalar)
  (block_scalar)
] @string

((string_scalar) @boolean
  (#any-of? @boolean
    "y" "Y" "yes" "Yes" "YES" "n" "N" "no" "No" "NO"
    "on" "On" "ON" "off" "Off" "OFF"))

[
  (integer_scalar)
  (float_scalar)
] @number

(comment) @comment

; gmacs: yaml-mode shows anchors and aliases like function names.
[
  (anchor)
  (alias)
] @function

(tag) @type

[
  (yaml_directive)
  (tag_directive)
  (reserved_directive)
] @attribute

; gmacs: keys are variable names, as in yaml-mode; quoted keys stay
; strings.

(block_mapping_pair
  key: (flow_node
    (plain_scalar
      (string_scalar) @variable.definition)))

(flow_mapping
  (_
    key: (flow_node
      (plain_scalar
        (string_scalar) @variable.definition))))

[
  ","
  "-"
  ":"
  ">"
  "?"
  "|"
] @punctuation.delimiter

[
  "["
  "]"
  "{"
  "}"
] @punctuation.bracket

[
  "*"
  "&"
] @punctuation.special

; gmacs: document markers look like comments, as in yaml-mode.
[
  "---"
  "..."
] @comment
