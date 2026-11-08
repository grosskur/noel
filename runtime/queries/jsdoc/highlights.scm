;; Highlight query for JavaScript's doc comments, noel's own, written
;; against tree-sitter-jsdoc's node types to give the faces the oracle
;; Emacs's js-ts-mode shows in a comment that starts with `/**`, which it
;; parses with the jsdoc grammar. The comment itself is in the doc face
;; (../javascript/highlights.scm); r0 puts these over it.

(tag_name) @r0.font-lock-doc-markup-face
(tag (identifier) @r0.font-lock-variable-name-face)
