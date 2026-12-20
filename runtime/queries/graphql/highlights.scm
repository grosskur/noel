;; GraphQL schemas and executable documents.
(comment) @r1.font-lock-comment-face
(description (string_value) @r1.font-lock-doc-face)
(string_value) @r2.font-lock-string-face
[(int_value) (float_value)] @r2.font-lock-number-face
[(boolean_value) (null_value)] @r2.font-lock-constant-face

[
  "directive"
  "enum"
  "extend"
  "fragment"
  "implements"
  "input"
  "interface"
  "mutation"
  "on"
  "query"
  "repeatable"
  "scalar"
  "schema"
  "subscription"
  "type"
  "union"
] @r1.font-lock-keyword-face

;; Directives and their locations.
(directive "@" @r1.font-lock-preprocessor-face (name) @r1.font-lock-preprocessor-face)
(directive_definition "@" @r1.font-lock-preprocessor-face (name) @r1.font-lock-preprocessor-face)
[(executable_directive_location) (type_system_directive_location)] @r2.font-lock-constant-face

;; Type definitions, extensions, and references.
[
  (scalar_type_definition (name) @r1.font-lock-type-face)
  (object_type_definition (name) @r1.font-lock-type-face)
  (interface_type_definition (name) @r1.font-lock-type-face)
  (union_type_definition (name) @r1.font-lock-type-face)
  (enum_type_definition (name) @r1.font-lock-type-face)
  (input_object_type_definition (name) @r1.font-lock-type-face)
  (scalar_type_extension (name) @r1.font-lock-type-face)
  (object_type_extension (name) @r1.font-lock-type-face)
  (interface_type_extension (name) @r1.font-lock-type-face)
  (union_type_extension (name) @r1.font-lock-type-face)
  (enum_type_extension (name) @r1.font-lock-type-face)
  (input_object_type_extension (name) @r1.font-lock-type-face)
]
(named_type (name) @r2.font-lock-type-face)

;; Operations, fragments, variables, fields, and enum values.
(operation_definition (name) @r1.font-lock-function-name-face)
(fragment_definition (fragment_name (name) @r1.font-lock-function-name-face))
(fragment_spread (fragment_name (name) @r2.font-lock-function-call-face))
(enum_value (name) @r2.font-lock-constant-face)
(variable) @r2.font-lock-variable-name-face
(field_definition (name) @r2.font-lock-property-name-face)
(input_value_definition (name) @r2.font-lock-variable-name-face)
(field (name) @r2.font-lock-property-use-face)
(alias (name) @r2.font-lock-property-name-face)
(argument (name) @r2.font-lock-variable-name-face)
(object_field (name) @r2.font-lock-property-name-face)
["!" "=" "|" "&" "..."] @r3.font-lock-operator-face
