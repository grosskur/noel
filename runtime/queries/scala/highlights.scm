;; Scala 2 and Scala 3.
((block_comment) @r1.font-lock-doc-face
 (#match? @r1.font-lock-doc-face "^/\\*\\*([^*/]|\\*[^/])"))
[(comment) (block_comment) (xml_comment)] @r2.font-lock-comment-face
["abstract" "as" "case" "catch" "class" "def" "derives" "do" "else" "enum"
  "export" "extends" "final" "finally" "for" "given" "if" "implicit" "import"
  "lazy" "macro" "match" "new" "object" "override" "package" "private"
  "protected" "return" "sealed" "then" "throw" "trait" "try" "type" "using"
  "val" "var" "while" "with" "yield"] @r1.font-lock-keyword-face
;; Scala 3 soft keywords and scanner-lexed modifiers / end markers.
(extension_definition "extension" @r1.font-lock-keyword-face)
[(end_marker) (opaque_modifier) (infix_modifier) (transparent_modifier)
  (open_modifier) (inline_modifier) (erased_modifier) (tracked_modifier)
  (into_modifier) (update_modifier) (consume_modifier)] @r1.font-lock-keyword-face
["super" "this"] @r1.font-lock-builtin-face
[(integer_literal) (floating_point_literal)] @r1.font-lock-number-face
[(boolean_literal) (null_literal)] @r1.font-lock-constant-face
(type_identifier) @r2.font-lock-type-face
(annotation name: (_) @r1.font-lock-preprocessor-face)
(using_directive_key) @r1.font-lock-preprocessor-face
(using_directive_value) @r1.font-lock-string-face
(class_definition name: (_) @r1.font-lock-type-face)
(object_definition name: (_) @r1.font-lock-type-face)
(package_object name: (_) @r1.font-lock-type-face)
(trait_definition name: (_) @r1.font-lock-type-face)
(enum_definition name: (_) @r1.font-lock-type-face)
(full_enum_case name: (_) @r1.font-lock-type-face)
(simple_enum_case name: (_) @r1.font-lock-type-face)
(type_definition name: (_) @r1.font-lock-type-face)
(function_definition name: (_) @r1.font-lock-function-name-face)
(function_declaration name: (_) @r1.font-lock-function-name-face)
(given_definition name: (_) @r1.font-lock-variable-name-face)
(class_parameter name: (_) @r2.font-lock-variable-name-face)
(parameter name: (_) @r2.font-lock-variable-name-face)
(binding name: (identifier) @r2.font-lock-variable-name-face)
(val_definition pattern: (identifier) @r2.font-lock-variable-name-face)
(var_definition pattern: (identifier) @r2.font-lock-variable-name-face)
(val_declaration name: (identifier) @r2.font-lock-variable-name-face)
(var_declaration name: (identifier) @r2.font-lock-variable-name-face)
(call_expression function: (identifier) @r2.font-lock-function-call-face)
(call_expression function: (field_expression field: (_) @r2.font-lock-function-call-face))
(generic_function function: (identifier) @r2.font-lock-function-call-face)
(generic_function function: (field_expression field: (_) @r2.font-lock-function-call-face))
(interpolated_string_expression interpolator: (identifier) @r2.font-lock-function-call-face)
(operator_identifier) @r2.font-lock-operator-face
(xml_name) @r2.font-lock-function-name-face
(xml_attribute key: (xml_name) @r2.font-lock-variable-name-face)
(identifier) @r3.font-lock-variable-use-face
(escape_sequence) @r1.font-lock-escape-face
(interpolation "$" @r1.font-lock-escape-face)
(interpolation) @r4.nil
[(string) (interpolated_string) (character_literal) (xml_string) (xml_cdata)] @r5.font-lock-string-face
