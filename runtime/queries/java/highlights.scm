;; Highlight query for Java, noel's own, written against tree-sitter-java's
;; node types to give the faces the oracle Emacs's java-ts-mode shows.
;; Captures are ranked (crates/noel-syntax/src/ranked.rs): a character
;; shows the face of the lowest rank over it. java-ts-mode's rules all
;; override, so its later ones rank lower here. Its operators, brackets
;; and delimiters are past the default font-lock level and have no face.

;; Names in capitals are constants, whatever else they are.
((identifier) @r1.font-lock-constant-face
 (#match? @r1.font-lock-constant-face "^[A-Z_][0-9A-Z_]*$"))
[(true) (false)] @r1.font-lock-constant-face

;; Calls, and names used in expressions.
(method_invocation object: (identifier) @r2.font-lock-variable-use-face)
(method_invocation name: (identifier) @r2.font-lock-function-call-face)
(argument_list (identifier) @r2.font-lock-variable-name-face)
(expression_statement (identifier) @r2.font-lock-variable-use-face)

;; What declarations declare.
(annotation_type_element_declaration name: (identifier) @r3.font-lock-function-name-face)
(method_declaration name: (identifier) @r3.font-lock-function-name-face)
(variable_declarator name: (identifier) @r3.font-lock-variable-name-face)
(element_value_pair key: (identifier) @r3.font-lock-property-use-face)
(formal_parameter name: (identifier) @r3.font-lock-variable-name-face)
(catch_formal_parameter name: (identifier) @r3.font-lock-variable-name-face)

;; Types. `var` is a type's name to the grammar, a keyword to Emacs.
[(boolean_type) (integral_type) (floating_point_type) (void_type)] @r4.font-lock-type-face
((type_identifier) @r4.font-lock-keyword-face
 (#eq? @r4.font-lock-keyword-face "var"))
(type_identifier) @r5.font-lock-type-face
((scoped_identifier name: (identifier) @r5.font-lock-type-face)
 (#match? @r5.font-lock-type-face "^[A-Z]"))
(scoped_identifier (identifier) @r6.font-lock-constant-face)
(method_reference (identifier) @r6.font-lock-type-face)
(annotation_type_declaration name: (identifier) @r6.font-lock-type-face)
(interface_declaration name: (identifier) @r6.font-lock-type-face)
(class_declaration name: (identifier) @r6.font-lock-type-face)
(record_declaration name: (identifier) @r6.font-lock-type-face)
(enum_declaration name: (identifier) @r6.font-lock-type-face)
(constructor_declaration name: (identifier) @r6.font-lock-type-face)
(compact_constructor_declaration name: (identifier) @r6.font-lock-type-face)

;; Literals.
(null_literal) @r7.font-lock-constant-face
[
  (binary_integer_literal) (decimal_integer_literal) (hex_integer_literal)
  (octal_integer_literal) (decimal_floating_point_literal)
  (hex_floating_point_literal)
] @r7.font-lock-number-face

(string_literal) @r8.font-lock-string-face

(annotation name: (identifier) @r9.font-lock-constant-face)
(marker_annotation name: (identifier) @r9.font-lock-constant-face)

[
  "abstract" "assert" "break" "case" "catch" "class" "continue" "default"
  "do" "else" "enum" "exports" "extends" "final" "finally" "for" "if"
  "implements" "import" "instanceof" "interface" "long" "module" "native"
  "new" "non-sealed" "open" "opens" "package" "permits" "private"
  "protected" "provides" "public" "record" "requires" "return" "sealed"
  "short" "static" "strictfp" "switch" "synchronized" "throw" "throws" "to"
  "transient" "transitive" "try" "uses" "volatile" "when" "while" "with"
  "yield" (this) (super)
] @r10.font-lock-keyword-face
(labeled_statement (identifier) @r10.font-lock-keyword-face)

[(line_comment) (block_comment)] @r11.font-lock-comment-face
