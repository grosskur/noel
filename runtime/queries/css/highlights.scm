;; Highlight query for CSS, noel's own, written against tree-sitter-css's
;; node types to give the faces the oracle Emacs's css-ts-mode shows at
;; its default level (design §15.4). Every rule leaves characters that
;; already have a face alone (`.unfaced`), in the mode's order.

;; Comments and strings.
(comment) @r1.font-lock-comment-face.unfaced
(string_value) @r2.font-lock-string-face.unfaced

;; At-rules and query keywords.
[
  "@media"
  "@import"
  "@charset"
  "@namespace"
  "@keyframes"
  "@supports"
] @r3.font-lock-builtin-face.unfaced
(at_keyword) @r3.font-lock-builtin-face.unfaced
["and" "or" "not" "only" "selector"] @r3.font-lock-keyword-face.unfaced

;; Plain property values.
(plain_value) @r4.font-lock-variable-name-face.unfaced

;; Attribute-selector operators.
["=" "~=" "^=" "|=" "*=" "$="] @r5.font-lock-operator-face.unfaced

;; Selectors.
(class_selector) @r6.css-selector.unfaced
(child_selector) @r6.css-selector.unfaced
(id_selector) @r6.css-selector.unfaced
(tag_name) @r6.css-selector.unfaced
(class_name) @r6.css-selector.unfaced
(keyframe_block (integer_value) @r6.css-selector.unfaced)

;; Properties and function names.
(property_name) @r7.css-property.unfaced
(function_name) @r8.font-lock-function-name-face.unfaced

;; Numeric values, units (where not already faced by their number) and !important.
(integer_value) @r9.font-lock-number-face.unfaced
(float_value) @r9.font-lock-number-face.unfaced
(unit) @r10.font-lock-constant-face.unfaced
(important) @r10.font-lock-builtin-face.unfaced

;; Query names and keyframe names.
(keyword_query) @r11.font-lock-property-use-face.unfaced
(feature_name) @r11.font-lock-property-use-face.unfaced
(keyframes_name) @r11.font-lock-property-use-face.unfaced

;; Brackets and parse errors.
["(" ")" "[" "]" "{" "}"] @r12.font-lock-bracket-face.unfaced
(ERROR) @r13.error.unfaced
