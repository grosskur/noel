;; Highlight query for TOML, noel's own, written against
;; tree-sitter-toml-ng's node types to give the faces the oracle Emacs's
;; toml-ts-mode shows. Captures are ranked (crates/noel-syntax/src/
;; ranked.rs): a character shows the face of the lowest rank over it.

(comment) @r1.font-lock-comment-face

;; Tables' names, in their brackets, and the keys of pairs.
(table [(bare_key) (dotted_key) (quoted_key)] @r2.font-lock-type-face)
(table_array_element [(bare_key) (dotted_key) (quoted_key)] @r2.font-lock-type-face)
(table ["[" "]"] @r2.font-lock-bracket-face)
(table_array_element ["[[" "]]"] @r2.font-lock-bracket-face)
;; A pair's dotted key's parts, not its dots.
(pair [(bare_key) (quoted_key)] @r2.font-lock-property-use-face)
(pair (dotted_key [(bare_key) (quoted_key)] @r2.font-lock-property-use-face))
(pair (dotted_key (dotted_key [(bare_key) (quoted_key)] @r2.font-lock-property-use-face)))
(pair
  (dotted_key
    (dotted_key (dotted_key [(bare_key) (quoted_key)] @r2.font-lock-property-use-face))))
(ERROR (bare_key) @r2.font-lock-property-use-face)

;; Values.
(escape_sequence) @r3.font-lock-escape-face
(string) @r4.font-lock-string-face
[(integer) (float)] @r4.font-lock-number-face
(boolean) @r4.font-lock-constant-face
