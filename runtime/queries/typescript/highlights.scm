;; Highlight query for TypeScript's own syntax, noel's own, after
;; ../ecma/highlights.scm (see there), to give the faces the oracle
;; Emacs's typescript-ts-mode shows.

;; The variables in interpolations.
(template_substitution (identifier) @r5.font-lock-variable-use-face)

;; Declarations.
(function_declaration name: (identifier) @r4.font-lock-function-name-face)
(function_expression name: (identifier) @r4.font-lock-function-name-face)
(method_definition name: (_) @r4.font-lock-function-name-face)
(variable_declarator
  name: (identifier) @r4.font-lock-function-name-face
  value: [(arrow_function) (function_expression)])
(variable_declarator name: (identifier) @r4.font-lock-variable-name-face)
(catch_clause parameter: (identifier) @r4.font-lock-variable-name-face)
(import_specifier alias: (identifier) @r4.font-lock-variable-name-face)
(import_specifier name: (identifier) @r4.font-lock-variable-name-face !alias)
(import_clause (identifier) @r4.font-lock-variable-name-face)
(namespace_import (identifier) @r4.font-lock-variable-name-face)
(pair key: [(property_identifier) (string)] @r4.font-lock-property-use-face)
(object (shorthand_property_identifier) @r4.font-lock-property-use-face)

;; Variables that patterns bind.
(object_pattern (shorthand_property_identifier_pattern) @r4.font-lock-variable-name-face)
(object_assignment_pattern
  left: (shorthand_property_identifier_pattern) @r4.font-lock-variable-name-face)
(array_pattern (identifier) @r4.font-lock-variable-name-face)
(for_in_statement left: (identifier) @r4.font-lock-variable-name-face)

;; Classes constructed are types (the first pattern for a node wins
;; within a rank).
(new_expression constructor: (identifier) @r5.font-lock-type-face)

;; Names written in capitals are constants, in the code that uses them,
;; and so is `console`; other capitalized names whose members are used are
;; types.
((identifier) @r5.font-lock-constant-face
 (#match? @r5.font-lock-constant-face "^[A-Z_][A-Z0-9_]*$"))
((identifier) @r5.font-lock-constant-face (#eq? @r5.font-lock-constant-face "console"))
((member_expression object: (identifier) @r5.font-lock-type-face)
 (#match? @r5.font-lock-type-face "^[A-Z]"))

;; Variables used as arguments, as values in objects, and as the
;; objects of member accesses.
(arguments (identifier) @r5.font-lock-variable-use-face)
(pair value: (identifier) @r5.font-lock-variable-use-face)
(member_expression object: (identifier) @r5.font-lock-variable-use-face)
(required_parameter pattern: (identifier) @r4.font-lock-variable-name-face)
(required_parameter value: (identifier) @r4.font-lock-variable-name-face)
(optional_parameter pattern: (identifier) @r4.font-lock-variable-name-face)
(property_signature name: (property_identifier) @r4.font-lock-property-name-face)
(public_field_definition name: (property_identifier) @r4.font-lock-property-name-face)
(enum_declaration name: (identifier) @r4.font-lock-type-face)
(internal_module name: (identifier) @r4.font-lock-type-face)
(enum_body (property_identifier) @r4.font-lock-type-face)
(enum_assignment name: (property_identifier) @r4.font-lock-type-face)

;; Classes extended are types (before ../ecma's capitals as constants
;; within a rank, as they are matched later: see the ranks there).
(extends_clause value: (identifier) @r4.font-lock-type-face)

;; The non-null assertion, and the variable it asserts of.
(member_expression object: (non_null_expression (identifier) @r5.font-lock-variable-use-face))
(non_null_expression "!" @r6.font-lock-keyword-face)

;; Types.
(type_identifier) @r6.font-lock-type-face
(predefined_type "void" @r6.font-lock-keyword-face)
(predefined_type) @r6.font-lock-type-face
(literal_type [(null) (undefined)] @r6.font-lock-constant-face)

;; Keywords, and `!` too.
(unary_expression operator: "!" @r6.font-lock-keyword-face)
[
  "abstract" "declare" "enum" "implements" "interface" "is" "keyof"
  "namespace" "override" "private" "protected" "public" "readonly"
  "satisfies" "type"
] @r6.font-lock-keyword-face
