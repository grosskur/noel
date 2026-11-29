;; Highlight query for C++, noel's own, written against tree-sitter-cpp's
;; node types to give the faces the oracle Emacs's c++-ts-mode shows.
;; Captures are ranked (crates/noel-syntax/src/ranked.rs): a character
;; shows the face of the lowest rank over it. c++-ts-mode's rules don't
;; override, so its earlier ones rank lower here, in its order; only an
;; escape sequence shows over what holds it. Its operators, brackets,
;; delimiters, calls and uses of variables and fields are past the
;; default font-lock level and have no face.

(escape_sequence) @r1.font-lock-escape-face

;; A comment that starts with `/**` is documentation.
((comment) @r2.font-lock-doc-face
 (#match? @r2.font-lock-doc-face "^/\\*\\*"))
(comment) @r2.font-lock-comment-face

;; The preprocessor: its directives, macros as functions, their
;; parameters and the names tested as variables.
(preproc_directive) @r3.font-lock-preprocessor-face
(preproc_def name: (identifier) @r3.font-lock-variable-name-face)
(preproc_ifdef name: (identifier) @r3.font-lock-variable-name-face)
(preproc_function_def name: (identifier) @r3.font-lock-function-name-face)
(preproc_params (identifier) @r3.font-lock-variable-name-face)
(preproc_defined
  "defined" @r3.font-lock-preprocessor-face
  "(" @r3.font-lock-preprocessor-face
  (identifier) @r3.font-lock-variable-name-face
  ")" @r3.font-lock-preprocessor-face)
[
  "#define" "#if" "#ifdef" "#ifndef" "#else" "#elif" "#endif" "#include"
] @r3.font-lock-preprocessor-face

[(true) (false) (null)] @r4.font-lock-constant-face

[
  "_Atomic" "break" "case" "const" "continue" "default" "do" "else" "enum"
  "extern" "for" "goto" "if" "inline" "register" "restrict" "return"
  "sizeof" "static" "struct" "switch" "typedef" "union" "volatile" "while"
  "__declspec" "__based" "__cdecl" "__clrcall" "__stdcall" "__fastcall"
  "__thiscall" "__vectorcall" "_unaligned" "__unaligned"
  "and" "and_eq" "bitand" "bitor" "compl" "not" "not_eq" "or" "or_eq" "xor"
  "xor_eq"
  "catch" "class" "co_await" "co_return" "co_yield" "concept" "consteval"
  "constexpr" "constinit" "decltype" "delete" "explicit" "final" "friend"
  "mutable" "namespace" "new" "noexcept" "operator" "override" "private"
  "protected" "public" "requires" "static_assert" "template" "throw" "try"
  "typename" "using" "thread_local" "virtual"
  (auto) (this)
] @r5.font-lock-keyword-face

[(string_literal) (system_lib_string) (raw_string_literal)] @r6.font-lock-string-face

(number_literal) @r7.font-lock-number-face
(char_literal) @r7.font-lock-constant-face

;; Types, the qualifiers that aren't keywords, and the scopes of
;; qualified names.
[
  (primitive_type) (type_identifier) (sized_type_specifier) (type_qualifier)
  "long" "short" "signed" "unsigned"
] @r8.font-lock-type-face
(namespace_identifier) @r8.font-lock-constant-face

;; What declarators declare: functions, fields and variables.
(destructor_name (identifier) @r9.font-lock-function-name-face)
(declaration declarator: (_) @r9.font-lock-variable-name-face.declarator)
(field_declaration declarator: (_) @r9.font-lock-variable-name-face.declarator)
(function_definition declarator: (_) @r9.font-lock-variable-name-face.declarator)
(ERROR (function_declarator) @r9.font-lock-variable-name-face.declarator)
(parameter_declaration declarator: (_) @r9.font-lock-variable-name-face.declarator)
(enumerator name: (identifier) @r9.font-lock-property-name-face)

;; What an assignment changes.
(assignment_expression left: (identifier) @r10.font-lock-variable-use-face)
(assignment_expression
  left: (field_expression field: (_) @r10.font-lock-property-use-face))
(assignment_expression
  left: (pointer_expression (identifier) @r10.font-lock-variable-use-face))
(assignment_expression
  left: (subscript_expression (identifier) @r10.font-lock-variable-use-face))
(init_declarator declarator: (_) @r10.font-lock-variable-name-face.declarator)

(labeled_statement label: (statement_identifier) @r11.font-lock-constant-face)
