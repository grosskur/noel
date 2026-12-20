;; Prisma schemas: `///` (comment) is a schema doc comment, `//` (developer_comment) is a regular comment.
(comment) @r1.font-lock-doc-face
(developer_comment) @r1.font-lock-comment-face
["datasource" "enum" "generator" "model" "type" "view"] @r1.font-lock-keyword-face
[(true) (false) (null)] @r1.font-lock-constant-face
(number) @r1.font-lock-number-face
(string) @r1.font-lock-string-face

;; Top-level declarations.
(model_declaration (identifier) @r1.font-lock-type-face)
(enum_declaration (identifier) @r1.font-lock-type-face)
(type_declaration (identifier) @r1.font-lock-type-face)
(view_declaration (identifier) @r1.font-lock-type-face)
(datasource_declaration (identifier) @r1.font-lock-variable-name-face)
(generator_declaration (identifier) @r1.font-lock-variable-name-face)

;; Columns, types, enum values, and config assignments.
(column_declaration
  (identifier) @r2.font-lock-property-name-face
  (column_type (identifier) @r2.font-lock-type-face))
(column_type (call_expression (identifier) @r2.font-lock-type-face))
(column_type (maybe) @r2.font-lock-operator-face)
(enumeral (identifier) @r2.font-lock-constant-face)
(assignment_expression (variable) @r2.font-lock-property-name-face)
(type_expression (identifier) @r2.font-lock-variable-name-face)

;; Attributes and function calls.
(attribute "@" @r1.font-lock-preprocessor-face)
(attribute (identifier) @r1.font-lock-preprocessor-face)
(attribute (call_expression (identifier) @r1.font-lock-preprocessor-face))
(attribute (call_expression (member_expression) @r1.font-lock-preprocessor-face))
(attribute (member_expression) @r1.font-lock-preprocessor-face)
(block_attribute_declaration "@@" @r1.font-lock-preprocessor-face)
(block_attribute_declaration (identifier) @r1.font-lock-preprocessor-face)
(block_attribute_declaration (call_expression (identifier) @r1.font-lock-preprocessor-face))
(block_attribute_declaration (call_expression (member_expression) @r1.font-lock-preprocessor-face))
(call_expression (identifier) @r2.font-lock-function-call-face)
