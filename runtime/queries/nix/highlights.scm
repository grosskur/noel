;; Nix expressions and attribute sets.
(comment) @r1.font-lock-comment-face
["assert" "else" "if" "in" "inherit" "let" "or" "rec" "then" "with"] @r1.font-lock-keyword-face
[(integer_expression) (float_expression)] @r1.font-lock-number-face
((variable_expression name: (identifier) @r1.font-lock-constant-face)
 (#any-of? @r1.font-lock-constant-face "true" "false" "null"))
((variable_expression name: (identifier) @r1.font-lock-builtin-face)
 (#any-of? @r1.font-lock-builtin-face "builtins" "import" "abort" "throw" "derivation" "map" "toString"))
(binding
  attrpath: (attrpath (identifier) @r1.font-lock-function-name-face .)
  expression: (function_expression))
(binding attrpath: (attrpath (identifier) @r2.font-lock-variable-name-face))
(formal name: (identifier) @r2.font-lock-variable-name-face)
(function_expression universal: (identifier) @r2.font-lock-variable-name-face)
(apply_expression function: (variable_expression (identifier) @r2.font-lock-function-call-face))
(identifier) @r3.font-lock-variable-use-face
(binary_expression operator: _ @r2.font-lock-operator-face)
(unary_expression operator: _ @r2.font-lock-operator-face)
(escape_sequence) @r1.font-lock-escape-face
(interpolation ["${" "}"] @r2.font-lock-escape-face)
(interpolation) @r4.nil
[(string_expression) (indented_string_expression) (path_expression)
  (hpath_expression) (spath_expression) (uri_expression)] @r5.font-lock-string-face
