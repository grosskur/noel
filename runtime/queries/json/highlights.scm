;; Highlight queries for json, vendored by `just sync-queries`.
;; gmacs's edits are in highlights.patch next to this file.

;; From tree-sitter-json 0.24.8, queries/highlights.scm.

(string) @string

; gmacs: the later pattern wins, so keys come after strings. They are
; keywords and numbers are constants, as json-mode shows them.

(pair
  key: (_) @keyword)

(number) @constant.numeric

[
  (null)
  (true)
  (false)
] @constant.builtin

(escape_sequence) @escape

(comment) @comment
