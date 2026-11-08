;; Highlight query for Go, noel's own, written against tree-sitter-go's
;; node types to give the faces the oracle Emacs's go-ts-mode shows
;; (tests/highlight/emacs/cache.go.json). Captures are ranked
;; (crates/noel-syntax/src/ranked.rs): a character shows the face of the
;; lowest rank over it.
;;
;; - r1: comments.
;; - r2: escapes in strings.
;; - r3: strings.
;; - r4: names where they are declared.
;; - r5: everything else: keywords, types, packages, literals.

(comment) @r1.font-lock-comment-face

(escape_sequence) @r2.font-lock-escape-face
[(interpreted_string_literal) (raw_string_literal) (rune_literal)] @r3.font-lock-string-face

;; Declarations: functions and methods, struct fields, constants and
;; variables, and the variables of parameters, short declarations and
;; range clauses.
(function_declaration name: (identifier) @r4.font-lock-function-name-face)
(method_declaration name: (field_identifier) @r4.font-lock-function-name-face)
(method_elem name: (field_identifier) @r4.font-lock-function-name-face)
(field_declaration name: (field_identifier) @r4.font-lock-property-name-face)
(const_spec (identifier) @r4.font-lock-constant-face)
(var_spec name: (identifier) @r4.font-lock-variable-name-face)
(parameter_declaration name: (identifier) @r4.font-lock-variable-name-face)
(variadic_parameter_declaration name: (identifier) @r4.font-lock-variable-name-face)
(short_var_declaration left: (expression_list (identifier) @r4.font-lock-variable-name-face))
(range_clause left: (expression_list (identifier) @r4.font-lock-variable-name-face))
(label_name) @r4.font-lock-constant-face

;; The built-in functions, where called.
((call_expression function: (identifier) @r4.font-lock-builtin-face)
 (#any-of? @r4.font-lock-builtin-face
   "append" "cap" "clear" "close" "complex" "copy" "delete" "imag" "len"
   "make" "max" "min" "new" "panic" "print" "println" "real" "recover"))

;; Types and packages.
[(type_identifier) (package_identifier)] @r5.font-lock-type-face

;; Literals.
[(int_literal) (float_literal) (imaginary_literal)] @r5.font-lock-number-face
[(nil) (true) (false) (iota)] @r5.font-lock-constant-face

;; Keywords.
[
  "break" "case" "chan" "const" "continue" "default" "defer" "else"
  "fallthrough" "for" "func" "go" "goto" "if" "import" "interface" "map"
  "package" "range" "return" "select" "struct" "switch" "type" "var"
] @r5.font-lock-keyword-face
