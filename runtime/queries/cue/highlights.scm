;; CUE.
(comment) @r1.font-lock-comment-face
[
  "and"
  "div"
  "else"
  "fallback"
  "for"
  "func"
  "if"
  "import"
  "in"
  "let"
  "mod"
  "or"
  "otherwise"
  "package"
  "quo"
  "rem"
  "try"
] @r1.font-lock-keyword-face
(attribute "@" @r1.font-lock-preprocessor-face name: (_) @r1.font-lock-preprocessor-face)
(package_identifier) @r1.font-lock-type-face
(primitive_type) @r2.font-lock-type-face
(builtin_function) @r2.font-lock-builtin-face
[(boolean) (null) (top) (bottom)] @r2.font-lock-constant-face
[(number) (float) (si_unit)] @r2.font-lock-number-face
[(escape_char) (escape_byte) (escape_unicode)] @r1.font-lock-escape-face
(label (identifier) @r2.font-lock-property-name-face)
((label (identifier) @r1.font-lock-type-face)
 (#match? @r1.font-lock-type-face "^#"))
(let_clause left: (identifier) @r2.font-lock-variable-name-face)
(call_expression function: (identifier) @r2.font-lock-function-call-face)
(call_expression function: (selector_expression (identifier) @r2.font-lock-function-call-face .))
[(interpolation) (raw_interpolation)] @r4.nil
(string) @r5.font-lock-string-face
