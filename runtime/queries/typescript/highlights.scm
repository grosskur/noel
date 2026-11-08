;; Highlight query for TypeScript's own syntax, noel's own, after
;; ../ecma/highlights.scm (see there), to give the faces the oracle
;; Emacs's typescript-ts-mode shows.

;; Declarations.
(required_parameter pattern: (identifier) @r4.font-lock-variable-name-face)
(required_parameter value: (identifier) @r4.font-lock-variable-name-face)
(optional_parameter pattern: (identifier) @r4.font-lock-variable-name-face)
(property_signature name: (property_identifier) @r4.font-lock-property-name-face)
(public_field_definition name: (property_identifier) @r4.font-lock-property-name-face)
(enum_declaration name: (identifier) @r4.font-lock-type-face)
(internal_module name: (identifier) @r4.font-lock-type-face)
(enum_body (property_identifier) @r4.font-lock-type-face)
(enum_assignment name: (property_identifier) @r4.font-lock-type-face)

;; Types.
(type_identifier) @r6.font-lock-type-face
(predefined_type "void" @r6.font-lock-keyword-face)
(predefined_type) @r6.font-lock-type-face
(literal_type [(null) (undefined)] @r6.font-lock-constant-face)

;; Keywords.
[
  "abstract" "declare" "enum" "implements" "interface" "is" "keyof"
  "namespace" "override" "private" "protected" "public" "readonly"
  "satisfies" "type"
] @r6.font-lock-keyword-face
