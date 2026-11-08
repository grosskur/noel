;; Highlight query for TSX's JSX, noel's own, after ../ecma and
;; ../typescript (see there), to give the faces the oracle Emacs's
;; tsx-ts-mode shows.

;; Tags and attributes' names, and the variables in JSX expressions.
(jsx_opening_element name: (_) @r4.typescript-ts-jsx-tag-face)
(jsx_closing_element name: (_) @r4.typescript-ts-jsx-tag-face)
(jsx_self_closing_element name: (_) @r4.typescript-ts-jsx-tag-face)
(jsx_attribute (property_identifier) @r4.typescript-ts-jsx-attribute-face)
(jsx_expression (identifier) @r5.font-lock-variable-use-face)
