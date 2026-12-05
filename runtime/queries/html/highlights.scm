;; Highlight query for HTML, noel's own, written against tree-sitter-html's
;; node types to give the faces the oracle Emacs's html-ts-mode shows at
;; its default level (design §15.4). All five rules override earlier ones,
;; so later rules in the mode carry lower ranks.

(attribute_name) @r1.font-lock-variable-name-face
(quoted_attribute_value) @r2.font-lock-string-face
(tag_name) @r3.font-lock-function-name-face
"doctype" @r4.font-lock-keyword-face
(comment) @r5.font-lock-comment-face
