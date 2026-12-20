;; Fish shell.
(comment) @r1.font-lock-comment-face
(escape_sequence) @r1.font-lock-escape-face
[
  "and"
  "begin"
  "case"
  "else"
  "end"
  "for"
  "function"
  "if"
  "in"
  "not"
  "or"
  "return"
  "switch"
  "while"
  (break)
  (continue)
] @r1.font-lock-keyword-face
[(integer) (float)] @r2.font-lock-number-face
(variable_expansion) @r2.font-lock-variable-name-face
(override_variable name: (variable_name) @r2.font-lock-variable-name-face)
(for_statement variable: (variable_name) @r2.font-lock-variable-name-face)
(function_definition name: (_) @r1.font-lock-function-name-face)
(command name: (word) @r2.font-lock-function-call-face)
(command_substitution) @r4.nil
[(double_quote_string) (single_quote_string)] @r5.font-lock-string-face
