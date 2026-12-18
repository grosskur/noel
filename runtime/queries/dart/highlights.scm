;; Dart declarations, expressions and string templates.
(documentation_comment) @r1.font-lock-doc-face
[(comment) (block_comment)] @r2.font-lock-comment-face
["abstract" "as" "assert" "async" "async*" "await" "base" "break" "case"
  "catch" "class" "const" "continue" "covariant" "default" "deferred" "do"
  "else" "enum" "export" "extends" "extension" "external" "factory" "final"
  "finally" "for" "get" "hide" "if" "implements" "import" "in" "interface"
  "is" "late" "library" "mixin" "new" "of" "on" "operator" "part" "required"
  "rethrow" "return" "sealed" "set" "show" "static" "switch" "sync*" "throw"
  "try" "typedef" "var" "when" "while" "with" "yield"] @r1.font-lock-keyword-face
["this" "super"] @r1.font-lock-builtin-face
[(true) (false) (null_literal) (symbol_literal)] @r1.font-lock-constant-face
[(decimal_floating_point_literal) (decimal_integer_literal) (hex_integer_literal)] @r1.font-lock-number-face
[(type_identifier) (void_type) "dynamic"] @r2.font-lock-type-face
(class_declaration name: (_) @r1.font-lock-type-face)
(enum_declaration name: (_) @r1.font-lock-type-face)
(mixin_declaration name: (_) @r1.font-lock-type-face)
(extension_declaration name: (_) @r1.font-lock-type-face)
(annotation name: (_) @r1.font-lock-preprocessor-face)
(function_signature name: (_) @r1.font-lock-function-name-face)
(getter_signature name: (_) @r1.font-lock-function-name-face)
(setter_signature name: (_) @r1.font-lock-function-name-face)
(constructor_signature name: (_) @r1.font-lock-function-name-face)
(constant_constructor_signature name: (_) @r1.font-lock-function-name-face)
(factory_constructor_signature name: (_) @r1.font-lock-function-name-face)
(formal_parameter name: (_) @r2.font-lock-variable-name-face)
(initialized_identifier name: (_) @r2.font-lock-variable-name-face)
(initialized_variable_declaration name: (_) @r2.font-lock-variable-name-face)
(call_expression function: (identifier) @r2.font-lock-function-call-face)
(call_expression function: (member_expression property: (_) @r2.font-lock-function-call-face))
[(identifier) (identifier_dollar_escaped)] @r3.font-lock-variable-use-face
(escape_sequence) @r1.font-lock-escape-face
(template_substitution ["$" "{" "}"] @r1.font-lock-escape-face)
(template_substitution) @r4.nil
(string_literal) @r5.font-lock-string-face
