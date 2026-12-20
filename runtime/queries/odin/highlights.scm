;; Odin.
[(comment) (block_comment)] @r1.font-lock-comment-face
(build_tag) @r1.font-lock-preprocessor-face
(tag) @r1.font-lock-preprocessor-face
(attribute (identifier) @r1.font-lock-preprocessor-face)
[
  "auto_cast"
  "bit_field"
  "bit_set"
  "break"
  "case"
  "cast"
  "continue"
  "defer"
  "distinct"
  "do"
  "dynamic"
  "else"
  "enum"
  "for"
  "foreign"
  "if"
  "import"
  "in"
  "map"
  "matrix"
  "not_in"
  "or_break"
  "or_continue"
  "or_else"
  "or_return"
  "package"
  "proc"
  "return"
  "struct"
  "switch"
  "transmute"
  "union"
  "using"
  "when"
  "where"
  (fallthrough_statement)
] @r1.font-lock-keyword-face
[(boolean) (nil) (uninitialized)] @r2.font-lock-constant-face
[(number) (float)] @r2.font-lock-number-face
(escape_sequence) @r1.font-lock-escape-face
[(string) (character)] @r3.font-lock-string-face
(package_declaration (identifier) @r1.font-lock-type-face)
(import_declaration alias: (identifier) @r2.font-lock-type-face)
(procedure_declaration (identifier) @r1.font-lock-function-name-face)
(overloaded_procedure_declaration (identifier) @r1.font-lock-function-name-face)
(struct_declaration (identifier) @r1.font-lock-type-face)
(enum_declaration (identifier) @r1.font-lock-type-face)
(union_declaration (identifier) @r1.font-lock-type-face)
(bit_field_declaration (identifier) @r1.font-lock-type-face)
(const_declaration (identifier) @r2.font-lock-constant-face)
(type (identifier) @r2.font-lock-type-face)
(call_expression function: (identifier) @r2.font-lock-function-call-face)
(selector_call_expression (identifier) @r2.font-lock-function-call-face)
(field (identifier) @r2.font-lock-property-name-face)
(field_identifier) @r2.font-lock-property-name-face
(parameter (identifier) @r2.font-lock-variable-name-face)
