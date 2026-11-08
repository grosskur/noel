;; Highlight query for JavaScript's names and JSX, noel's own, after
;; ../ecma/highlights.scm (see there for the ranks), to give the faces
;; the oracle Emacs's js-ts-mode shows, which are fewer than
;; typescript-ts-mode's: only an assignment's targets are shown where
;; names are used.

;; Doc comments, which ../jsdoc/highlights.scm highlights in.
((comment) @r1.font-lock-doc-face (#match? @r1.font-lock-doc-face "^/[*][*]"))

;; Classes and functions named in capitals are constants.
((identifier) @r4.font-lock-constant-face
 (#match? @r4.font-lock-constant-face "^[A-Z_][A-Z0-9_]*$"))

;; Declarations.
(function_declaration name: (identifier) @r4.font-lock-function-name-face)
(function_expression name: (identifier) @r4.font-lock-function-name-face)
(method_definition name: (_) @r4.font-lock-function-name-face)
(class_declaration name: (identifier) @r4.font-lock-type-face)
(variable_declarator name: (identifier) @r4.font-lock-variable-name-face)
(variable_declarator name: (array_pattern (identifier) @r4.font-lock-variable-name-face))
(formal_parameters (identifier) @r4.font-lock-variable-name-face)
(catch_clause parameter: (identifier) @r4.font-lock-variable-name-face)
(import_specifier alias: (identifier) @r4.font-lock-variable-name-face)
(import_specifier name: (identifier) @r4.font-lock-variable-name-face !alias)
(import_clause (identifier) @r4.font-lock-variable-name-face)
(namespace_import (identifier) @r4.font-lock-variable-name-face)

;; What an assignment changes: a variable, or a member of one.
(assignment_expression left: (identifier) @r5.font-lock-variable-use-face)
(assignment_expression
  left: (member_expression
          object: (identifier) @r5.font-lock-variable-use-face))
(assignment_expression
  left: (member_expression
          object: (member_expression
                    object: (identifier) @r5.font-lock-variable-use-face)))
(assignment_expression
  left: (member_expression
          property: (property_identifier) @r5.font-lock-property-use-face))
(assignment_expression
  left: (member_expression
          object: (member_expression
                    property: (property_identifier) @r5.font-lock-property-use-face)))

;; JSX: tags as calls, attributes as constants.
(jsx_opening_element name: (_) @r4.font-lock-function-call-face)
(jsx_closing_element name: (_) @r4.font-lock-function-call-face)
(jsx_self_closing_element name: (_) @r4.font-lock-function-call-face)
(jsx_attribute (property_identifier) @r4.font-lock-constant-face)
