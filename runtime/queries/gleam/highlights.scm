;; Gleam.
[(module_comment) (statement_comment)] @r1.font-lock-doc-face
(comment) @r2.font-lock-comment-face
[
  (visibility_modifier)
  (opacity_modifier)
  "as"
  "assert"
  "case"
  "const"
  "echo"
  "external"
  "fn"
  "if"
  "import"
  "let"
  "panic"
  "todo"
  "type"
  "use"
] @r1.font-lock-keyword-face
(attribute
  "@" @r1.font-lock-preprocessor-face
  name: (identifier) @r1.font-lock-preprocessor-face)
(escape_sequence) @r1.font-lock-escape-face
(string) @r3.font-lock-string-face
[(integer) (float)] @r2.font-lock-number-face
(function name: (identifier) @r1.font-lock-function-name-face)
(external_function name: (identifier) @r1.font-lock-function-name-face)
(constant name: (identifier) @r1.font-lock-constant-face)
(function_parameter name: (identifier) @r2.font-lock-variable-name-face)
(function_call function: (identifier) @r2.font-lock-function-call-face)
(function_call function: (field_access field: (label) @r2.font-lock-function-call-face))
(type_identifier) @r2.font-lock-type-face
(remote_type_identifier) @r2.font-lock-type-face
(constructor_name) @r2.font-lock-constant-face
(module) @r2.font-lock-type-face
(import alias: (identifier) @r2.font-lock-type-face)
(label) @r3.font-lock-property-name-face
(bit_string_segment_option) @r2.font-lock-builtin-face
(discard) @r2.font-lock-comment-face
(binary_expression operator: _ @r3.font-lock-operator-face)
