;; Highlight query for C, noel's own, written against tree-sitter-c's node
;; types to give the faces the oracle Emacs's c-ts-mode shows. Captures
;; are ranked (crates/noel-syntax/src/ranked.rs): a character shows the
;; face of the lowest rank over it.

(comment) @r1.font-lock-comment-face

(escape_sequence) @r2.font-lock-escape-face
[(string_literal) (system_lib_string)] @r3.font-lock-string-face
(char_literal) @r3.font-lock-constant-face

;; The preprocessor: its directives, macros as functions, their
;; parameters and the names tested as variables.
[
  "#define" "#elif" "#elifdef" "#elifndef" "#else" "#endif" "#if" "#ifdef"
  "#ifndef" "#include"
] @r4.font-lock-preprocessor-face
(preproc_directive) @r4.font-lock-preprocessor-face
(preproc_function_def name: (identifier) @r4.font-lock-function-name-face)
(preproc_def name: (identifier) @r4.font-lock-variable-name-face)
(preproc_params (identifier) @r4.font-lock-variable-name-face)
(preproc_ifdef name: (identifier) @r4.font-lock-variable-name-face)
;; `defined (NAME)`, where it has its parentheses.
(preproc_defined
  "defined" @r4.font-lock-preprocessor-face
  "(" @r4.font-lock-preprocessor-face
  (identifier) @r4.font-lock-variable-name-face
  ")" @r4.font-lock-preprocessor-face)

;; What declarators declare: functions, then variables and fields.
(function_declarator declarator: (identifier) @r4.font-lock-function-name-face)
(field_declaration declarator: (field_identifier) @r4.font-lock-property-name-face)
(enumerator name: (identifier) @r4.font-lock-property-name-face)
(init_declarator declarator: (identifier) @r4.font-lock-variable-name-face)
(declaration declarator: (identifier) @r4.font-lock-variable-name-face)
(array_declarator declarator: (_) @r4.font-lock-variable-name-face)
(pointer_declarator declarator: [(identifier) (field_identifier)] @r4.font-lock-variable-name-face)
(parameter_declaration declarator: (identifier) @r4.font-lock-variable-name-face)

;; What an assignment changes, and labels.
(assignment_expression left: (identifier) @r4.font-lock-variable-use-face)
(labeled_statement label: (statement_identifier) @r4.font-lock-constant-face)

;; Types and literals.
[(primitive_type) (type_identifier) (sized_type_specifier)] @r5.font-lock-type-face
(number_literal) @r5.font-lock-number-face
[(true) (false) (null)] @r5.font-lock-constant-face

[
  "break" "case" "const" "continue" "default" "do" "else" "enum" "extern"
  "for" "goto" "if" "inline" "register" "restrict" "return" "sizeof"
  "static" "struct" "switch" "typedef" "union" "volatile" "while"
] @r5.font-lock-keyword-face
