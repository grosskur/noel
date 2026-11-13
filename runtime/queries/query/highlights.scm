;; Highlight query for tree-sitter's queries, noel's own, written against
;; tree-sitter-tsquery's node types. No Emacs mode highlights them to
;; compare with: Emacs opens this file as Scheme. Captures are ranked
;; (crates/noel-syntax/src/ranked.rs): a character shows the face of the
;; lowest rank over it, so an escape's face hides the string around it.

(comment) @r1.font-lock-comment-face
(escape_sequence) @r2.font-lock-escape-face
(string) @r3.font-lock-string-face

;; A node's kind, with its supertype, and the kind of a missing one.
(named_node name: (identifier) @r1.font-lock-type-face)
(named_node supertype: (identifier) @r1.font-lock-type-face)
(missing_node name: (identifier) @r1.font-lock-type-face)
"MISSING" @r1.font-lock-keyword-face
(named_node name: "_" @r1.font-lock-builtin-face)
(anonymous_node name: "_" @r1.font-lock-builtin-face)

;; Fields, and `!field`.
(field_definition name: (identifier) @r1.font-lock-property-name-face)
(negated_field
  "!" @r1.font-lock-negation-char-face
  (identifier) @r1.font-lock-property-name-face)

;; Captures, with their `@`.
(capture) @r1.font-lock-variable-name-face

;; A predicate's name, from its `#` to its `?` or `!`.
(predicate ["#" "."] @r1.font-lock-function-call-face)
(predicate name: (identifier) @r1.font-lock-function-call-face)
(predicate_type) @r1.font-lock-function-call-face

;; Quantifiers and anchors.
(quantifier) @r1.font-lock-operator-face
"." @r2.font-lock-operator-face

["(" ")" "[" "]"] @r1.font-lock-bracket-face
[":" "/"] @r1.font-lock-delimiter-face
