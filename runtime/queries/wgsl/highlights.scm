;; WGSL / WESL.
[(line_comment) (block_comment)] @r1.font-lock-comment-face
[
  "alias"
  "as"
  "break"
  "case"
  "const"
  "const_assert"
  "continue"
  "continuing"
  "default"
  "diagnostic"
  "discard"
  "else"
  "enable"
  "fn"
  "for"
  "if"
  "import"
  "let"
  "loop"
  "override"
  "private"
  "public"
  "requires"
  "return"
  "struct"
  "switch"
  "var"
  "virtual"
  "while"
] @r1.font-lock-keyword-face
(attribute) @r1.font-lock-preprocessor-face
[(preproc_directive) (preproc_bevy_import) (preproc_custom)] @r1.font-lock-preprocessor-face
(bool_literal) @r2.font-lock-constant-face
[(int_literal) (decimal_int_literal) (hex_int_literal) (float_literal)] @r2.font-lock-number-face
(function_header (identifier) @r1.font-lock-function-name-face)
(struct_decl name: (identifier) @r1.font-lock-type-face)
(type_alias_decl (identifier) @r1.font-lock-type-face)
(type_specifier (identifier) @r2.font-lock-type-face)
(type_specifier (template_list (identifier) @r2.font-lock-type-face))
(variable_decl (template_list (identifier) @r2.font-lock-keyword-face))
(call_expression (identifier) @r2.font-lock-function-call-face)
(func_call_statement (identifier) @r2.font-lock-function-call-face)
(struct_member name: (identifier) @r2.font-lock-property-name-face)
(named_component_expression component: (_) @r2.font-lock-property-name-face)
(param name: (identifier) @r2.font-lock-variable-name-face)
