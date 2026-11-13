;; Highlight query for Protocol Buffers' text format, noel's own, written
;; against the vendored textproto grammar's node types. No Emacs mode
;; highlights these files to compare with, so the faces are the ones the
;; oracle Emacs's json-ts-mode gives the same things: names, values,
;; brackets and delimiters. Captures are ranked
;; (crates/noel-syntax/src/ranked.rs): a character shows the face of the
;; lowest rank over it, so an escape's face hides the string around it.

(comment) @r1.font-lock-comment-face

;; A field's name. An extension's is a name in brackets, and an Any's is
;; its type after the URL's domain.
(field_name (identifier) @r1.font-lock-property-use-face)
(extension_name (type_name) @r1.font-lock-property-use-face)
(any_name (type_name) @r1.font-lock-type-face)

;; Values: an identifier is an enum's value, `true`, `inf` or `nan`.
(string_escape) @r2.font-lock-escape-face
(string) @r3.font-lock-string-face
(number) @r1.font-lock-number-face
(scalar_value [(identifier) (signed_identifier)] @r1.font-lock-constant-face)

["{" "}" "[" "]" "<" ">"] @r1.font-lock-bracket-face
[":" "," ";"] @r1.font-lock-delimiter-face
