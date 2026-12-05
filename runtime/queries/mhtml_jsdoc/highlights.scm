;; Highlight query for JSDoc inside mhtml-ts-mode's embedded JavaScript,
;; noel's own, written against tree-sitter-jsdoc's node types to give the
;; faces the oracle Emacs's mhtml-ts-mode shows (where `bracket` and
;; `property` are active at the default level). Later rules override.

(identifier) @r0.font-lock-variable-name-face
(type) @r1.font-lock-type-face
["{" "}"] @r2.font-lock-bracket-face
(tag_name) @r3.font-lock-doc-markup-face
(document) @r4.font-lock-doc-face
