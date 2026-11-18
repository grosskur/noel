;; Highlight query for Zig, noel's own, written against tree-sitter-zig's
;; node types. No Emacs mode highlights Zig to compare with: the faces
;; are those rust-ts-mode and go-ts-mode give the same things. Captures
;; are ranked (crates/noel-syntax/src/ranked.rs): a character shows the
;; face of the lowest rank over it.
;;
;; - r1: comments.
;; - r2: escapes in strings.
;; - r3: strings and characters.
;; - r4: the names that declarations introduce, and builtins.
;; - r5: everything else: keywords, types, literals.

;; Comments, `///` and `//!` in the doc face (the first pattern for a
;; node wins within a rank).
((comment) @r1.font-lock-doc-face
 (#match? @r1.font-lock-doc-face "^//(!|/([^/]|$))"))
(comment) @r1.font-lock-comment-face

(escape_sequence) @r2.font-lock-escape-face
[(string) (multiline_string) (character)] @r3.font-lock-string-face

;; Functions and fields where they are declared.
(function_declaration name: (identifier) @r4.font-lock-function-name-face)
(function_signature name: (identifier) @r4.font-lock-function-name-face)
(container_field name: (identifier) @r4.font-lock-property-name-face)

;; A name that starts with a capital letter, as types are written, and
;; one declared as a container or an error set.
((identifier) @r4.font-lock-type-face
 (#match? @r4.font-lock-type-face "^[A-Z]"))
(variable_declaration
  (identifier) @r4.font-lock-type-face
  "="
  [
    (struct_declaration)
    (enum_declaration)
    (union_declaration)
    (opaque_declaration)
    (error_set_declaration)
  ])

;; Variables where they are declared: constants and variables,
;; parameters and captures.
(variable_declaration "const" . (identifier) @r4.font-lock-variable-name-face)
(variable_declaration "var" . (identifier) @r4.font-lock-variable-name-face)
(parameter name: (identifier) @r4.font-lock-variable-name-face)
(payload (identifier) @r4.font-lock-variable-name-face)

;; Labels, where they are declared and where they are named.
(block_label (identifier) @r4.font-lock-constant-face)
(break_label (identifier) @r4.font-lock-constant-face)

;; Builtins, with their `@`.
(builtin_identifier) @r4.font-lock-builtin-face

;; A field's name in an initializer, `.name = value`, has no face.
(initializer_list
  (assignment_expression
    left: (field_expression !object member: (identifier) @r4.nil)))

;; An enum literal, `.name`.
(field_expression !object member: (identifier) @r5.font-lock-constant-face)

;; Types.
(builtin_type) @r5.font-lock-type-face

;; Literals.
[(integer) (float)] @r5.font-lock-number-face
[(boolean) "null" "undefined"] @r5.font-lock-constant-face

;; Keywords.
[
  "addrspace" "align" "allowzero" "and" "anyframe" "anytype" "asm" "async"
  "await" "break" "callconv" "catch" "comptime" "const" "continue" "defer"
  "else" "enum" "errdefer" "error" "export" "extern" "fn" "for" "if"
  "inline" "linksection" "noalias" "noinline" "nosuspend" "opaque" "or"
  "orelse" "packed" "pub" "resume" "return" "struct" "suspend" "switch"
  "test" "threadlocal" "try" "union" "unreachable" "usingnamespace" "var"
  "volatile" "while"
] @r5.font-lock-keyword-face
