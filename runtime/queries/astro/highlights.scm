;; Astro components (frontmatter TS, <script>, <style>, and {...} expressions are overlaid).
(comment) @r1.font-lock-comment-face
(frontmatter "---" @r1.font-lock-preprocessor-face)
(doctype) @r2.font-lock-preprocessor-face
(tag_name) @r2.font-lock-function-name-face
(erroneous_end_tag_name) @r2.font-lock-warning-face
((attribute_name) @r1.font-lock-builtin-face
 (#match? @r1.font-lock-builtin-face "^(client|is|set|define|transition|class):"))
(attribute_name) @r2.font-lock-variable-name-face
[(quoted_attribute_value) (attribute_value) (attribute_backtick_string)] @r2.font-lock-string-face
(html_interpolation ["{" "}"] @r3.font-lock-bracket-face)
(attribute_interpolation ["{" "}"] @r3.font-lock-bracket-face)
