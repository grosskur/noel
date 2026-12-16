;; HEEx templates. Elixir expressions use their own parser.
(comment) @r1.font-lock-comment-face
[(tag_name) (component_name) (slot_name)] @r2.font-lock-function-name-face
(attribute_name) @r2.font-lock-variable-name-face
(special_attribute_name) @r2.font-lock-keyword-face
(quoted_attribute_value) @r2.font-lock-string-face
(doctype) @r2.font-lock-preprocessor-face
;; The closing end is a separate fragment from the opening do.
(ending_expression_value) @r1.font-lock-keyword-face.skipblank
