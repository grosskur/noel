;; Highlight query for Swift, noel's own, written against
;; tree-sitter-swift's node types. No Emacs mode highlights Swift to
;; compare with: the faces are those rust-ts-mode and go-ts-mode give
;; the same things. Captures are ranked (crates/noel-syntax/src/ranked.rs):
;; a character shows the face of the lowest rank over it.
;;
;; - r1: comments and shebang.
;; - r2: string escapes and interpolation delimiters.
;; - r3: strings and regex literals.
;; - r4: declarations, attributes, directives, macros, labels, builtins.
;; - r5: keywords, types, numbers, constants.

;; Comments: `///` and `/** ... */` in the doc face (the first pattern
;; for a node wins within a rank).
((comment) @r1.font-lock-doc-face
 (#match? @r1.font-lock-doc-face "^///([^/]|$)"))
((multiline_comment) @r1.font-lock-doc-face
 (#match? @r1.font-lock-doc-face "^/\\*\\*([^*]|\\*[^/])"))
[(comment) (multiline_comment)] @r1.font-lock-comment-face
(shebang_line) @r1.font-lock-comment-face

;; String escapes and interpolation delimiters.
(str_escaped_char) @r2.font-lock-escape-face
(line_string_literal ["\\(" ")"] @r2.font-lock-misc-punctuation-face)
(multi_line_string_literal ["\\(" ")"] @r2.font-lock-misc-punctuation-face)
(raw_str_interpolation [(raw_str_interpolation_start) ")"] @r2.font-lock-misc-punctuation-face)

;; Strings: capture the quotes and text chunks at r3, claim remaining
;; unfaced tokens inside interpolations with r6.nil so code faces show
;; through (including nested strings at r3), and cover any gap around
;; raw-string interpolations at r7.
[
  "\"" "\"\"\""
  (line_str_text)
  (multi_line_str_text)
  (raw_str_part)
  (raw_str_end_part)
  (raw_str_continuing_indicator)
] @r3.font-lock-string-face
(interpolated_expression) @r6.nil
[
  (line_string_literal)
  (multi_line_string_literal)
  (raw_string_literal)
] @r7.font-lock-string-face
(regex_literal) @r3.font-lock-regexp-face

;; Compiler directives, diagnostics, macros, special literals and
;; attributes.
(directive) @r4.font-lock-preprocessor-face
[
  (diagnostic)
  (availability_condition)
  (playground_literal)
  (key_path_string_expression)
  (selector_expression)
  (external_macro_definition)
  (special_literal)
] @r4.font-lock-preprocessor-face
(macro_invocation "#" @r4.font-lock-preprocessor-face (simple_identifier) @r4.font-lock-preprocessor-face)
(attribute "@" @r4.font-lock-preprocessor-face (user_type (type_identifier) @r4.font-lock-preprocessor-face))
["@escaping" "@autoclosure"] @r4.font-lock-preprocessor-face

;; Functions, initializers, subscripts and macros where they are
;; declared.
(function_declaration name: (simple_identifier) @r4.font-lock-function-name-face)
(protocol_function_declaration name: (simple_identifier) @r4.font-lock-function-name-face)
(init_declaration "init" @r4.font-lock-function-name-face)
(deinit_declaration "deinit" @r4.font-lock-function-name-face)
(subscript_declaration "subscript" @r4.font-lock-function-name-face)
(macro_declaration (simple_identifier) @r4.font-lock-function-name-face)

;; Stored and computed properties in types, and enum cases.
(class_body (property_declaration (pattern bound_identifier: (simple_identifier) @r4.font-lock-property-name-face)))
(enum_class_body (property_declaration (pattern bound_identifier: (simple_identifier) @r4.font-lock-property-name-face)))
(protocol_property_declaration (pattern bound_identifier: (simple_identifier) @r4.font-lock-property-name-face))
(enum_entry name: (simple_identifier) @r4.font-lock-property-name-face)

;; Local bindings, parameters, closure parameters and loop/catch items.
(pattern bound_identifier: (simple_identifier) @r4.font-lock-variable-name-face)
((parameter external_name: (simple_identifier) @r4.font-lock-variable-name-face)
 (#not-eq? @r4.font-lock-variable-name-face "_"))
(parameter name: (simple_identifier) @r4.font-lock-variable-name-face)
(lambda_parameter name: (simple_identifier) @r4.font-lock-variable-name-face)
(if_statement bound_identifier: (simple_identifier) @r4.font-lock-variable-name-face)
(guard_statement bound_identifier: (simple_identifier) @r4.font-lock-variable-name-face)
(while_statement bound_identifier: (simple_identifier) @r4.font-lock-variable-name-face)
(capture_list_item name: (simple_identifier) @r4.font-lock-variable-name-face)

;; Labels and builtins.
(statement_label) @r4.font-lock-constant-face
(control_transfer_statement
  ["break" "continue"]
  result: (simple_identifier) @r4.font-lock-constant-face)
[(self_expression) (super_expression)] @r4.font-lock-builtin-face

;; Keywords and modifiers (before `(type_identifier)` so contextual
;; keywords like `async` in function types keep the keyword face).
[
  (visibility_modifier)
  (member_modifier)
  (function_modifier)
  (property_modifier)
  (parameter_modifier)
  (inheritance_modifier)
  (mutation_modifier)
  (ownership_modifier)
  (property_behavior_modifier)
  (throws)
  (where_keyword)
  (getter_specifier)
  (setter_specifier)
  (modify_specifier)
  (else)
  (as_operator)
  (try_operator)
  (throw_keyword)
  (catch_keyword)
  (default_keyword)
] @r5.font-lock-keyword-face

[
  "actor" "any" "associatedtype" "async" "await" "borrowing" "break"
  "case" "class" "consume" "consuming" "continue" "convenience" "copy"
  "didSet" "discard" "distributed" "do" "dynamic" "each" "enum"
  "extension" "fallthrough" "fileprivate" "final" "for" "func" "get"
  "guard" "if" "import" "in" "indirect" "infix" "inout" "internal" "is"
  "isolated" "lazy" "let" "macro" "_modify" "mutating" "nonisolated"
  "nonmutating" "nonsending" "open" "operator" "optional" "override"
  "package" "postfix" "precedencegroup" "prefix" "private" "protocol"
  "public" "repeat" "required" "return" "sending" "set" "some" "static"
  "struct" "switch" "typealias" "unowned" "unsafe" "var" "weak" "while"
  "willSet" "yield"
] @r5.font-lock-keyword-face
((simple_identifier) @r5.font-lock-keyword-face
 (#eq? @r5.font-lock-keyword-face "defer"))

;; Types, type constraints, and capitalized targets in `TypeName.member`.
(type_identifier) @r5.font-lock-type-face
(inheritance_constraint
  constrained_type: (identifier (simple_identifier) @r5.font-lock-type-face))
(equality_constraint
  constrained_type: (identifier (simple_identifier) @r5.font-lock-type-face))
((navigation_expression target: (simple_identifier) @r5.font-lock-type-face)
 (#match? @r5.font-lock-type-face "^[A-Z]"))
(class_declaration name: (type_identifier) @r4.font-lock-type-face)
(class_declaration name: (user_type (type_identifier) @r4.font-lock-type-face))
(protocol_declaration name: (type_identifier) @r4.font-lock-type-face)
(typealias_declaration name: (type_identifier) @r4.font-lock-type-face)
(associatedtype_declaration name: (type_identifier) @r4.font-lock-type-face)

;; Literals and implicit member expressions (`.none`, `.leading`).
[
  (integer_literal)
  (hex_literal)
  (oct_literal)
  (bin_literal)
  (real_literal)
] @r5.font-lock-number-face
[(boolean_literal) (nil_literal)] @r5.font-lock-constant-face
(prefix_expression
  operation: "."
  target: (simple_identifier) @r5.font-lock-constant-face)
(pattern "." (simple_identifier) @r5.font-lock-constant-face)
