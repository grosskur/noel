;; Highlight query for Kotlin, noel's own, written against the node types
;; of the grammar vendored in third_party/grammars/kotlin. No built-in Emacs mode highlights
;; Kotlin to compare with: the faces follow rust-ts-mode, java-ts-mode
;; and ecma's conventions. Captures are ranked
;; (crates/noel-syntax/src/ranked.rs): a character shows the face of the
;; lowest rank over it.
;;
;; - r1: comments, KDoc, and shebangs.
;; - r2: escapes in strings/characters, and string template delimiters.
;; - r3: strings and characters (leaving `${...}` and `$name` as code).
;; - r4: declarations, annotations, labels, and constants.
;; - r5: keywords, types, and literals.

;; Comments, with `/** ... */` KDoc in the doc face (excluding empty `/**/`).
((block_comment) @r1.font-lock-doc-face
 (#match? @r1.font-lock-doc-face "^/\\*\\*([^*/]|\\*[^/])"))
[(line_comment) (block_comment) (shebang)] @r1.font-lock-comment-face

;; Escapes and string template delimiters.
(escape_sequence) @r2.font-lock-escape-face
(interpolation ["$" "${" "}"] @r2.font-lock-misc-punctuation-face)

;; Strings and characters; capture quotes and content rather than the
;; whole string so code inside interpolations is highlighted normally.
(string_literal
  ["\"" (string_prefix) (string_content)] @r3.font-lock-string-face)
(multiline_string_literal
  ["\"\"\"" (string_prefix) (string_content)] @r3.font-lock-string-face)
(character_literal) @r3.font-lock-string-face

;; Annotations, including `@file:...` and use-site targets; arguments
;; keep their own expression faces.
(annotation "@" @r4.font-lock-preprocessor-face)
(annotation (use_site_target) @r4.font-lock-preprocessor-face)
(annotation (user_type) @r4.font-lock-preprocessor-face)
(annotation
  (constructor_invocation (user_type) @r4.font-lock-preprocessor-face))
(file_annotation ["@" "file" ":"] @r4.font-lock-preprocessor-face)
(file_annotation (user_type) @r4.font-lock-preprocessor-face)
(file_annotation
  (constructor_invocation (user_type) @r4.font-lock-preprocessor-face))

;; Declarations: functions, types, enum entries, properties, parameters,
;; and bindings.
(function_declaration name: (identifier) @r4.font-lock-function-name-face)
(class_declaration name: (identifier) @r4.font-lock-type-face)
(object_declaration name: (identifier) @r4.font-lock-type-face)
(companion_object name: (identifier) @r4.font-lock-type-face)
(type_alias type: (identifier) @r4.font-lock-type-face)
(enum_entry (identifier) @r4.font-lock-constant-face)

(property_declaration
  (modifiers (property_modifier))
  (variable_declaration (identifier) @r4.font-lock-constant-face))
(property_declaration
  (variable_declaration (identifier) @r4.font-lock-variable-name-face))
(property_declaration
  (multi_variable_declaration
    (variable_declaration (identifier) @r4.font-lock-variable-name-face)))
(class_parameter (identifier) @r4.font-lock-variable-name-face . ":")
(parameter (identifier) @r4.font-lock-variable-name-face)
(lambda_parameters
  (variable_declaration (identifier) @r4.font-lock-variable-name-face))
(lambda_parameters
  (multi_variable_declaration
    (variable_declaration (identifier) @r4.font-lock-variable-name-face)))
(for_statement
  (variable_declaration (identifier) @r4.font-lock-variable-name-face))
(for_statement
  (multi_variable_declaration
    (variable_declaration (identifier) @r4.font-lock-variable-name-face)))
(when_subject
  (variable_declaration (identifier) @r4.font-lock-variable-name-face))
(catch_block (identifier) @r4.font-lock-variable-name-face)
(setter (identifier) @r4.font-lock-variable-name-face . [":" "=" ")"])

;; Labels (`loop@`, `return@forEach`, `this@Outer`, `super@Base`).
((label) @r4.font-lock-keyword-face
 (#any-of? @r4.font-lock-keyword-face "break@" "continue@"))
(label) @r4.font-lock-constant-face
(return_expression label: (identifier) @r4.font-lock-constant-face)
(this_expression "this@" (identifier) @r4.font-lock-constant-face)
(super_expression (identifier) @r4.font-lock-constant-face)

;; SCREAMING_SNAKE_CASE constants (require an underscore so acronyms
;; like `URL` or `IO` keep the type face).
((identifier) @r4.font-lock-constant-face
 (#match? @r4.font-lock-constant-face "^[A-Z][A-Z0-9]*_[A-Z0-9_]*$"))

;; Types, and PascalCase references (constructors, companions, enums).
(user_type (identifier) @r5.font-lock-type-face)
(type_parameter (identifier) @r5.font-lock-type-face)
(type_constraint (identifier) @r5.font-lock-type-face)
((identifier) @r5.font-lock-type-face
 (#match? @r5.font-lock-type-face "^[A-Z]"))

;; Literals.
[(number_literal) (float_literal)] @r5.font-lock-number-face
((identifier) @r5.font-lock-constant-face
 (#any-of? @r5.font-lock-constant-face "true" "false" "null"))

;; Keywords and modifiers.
[
  "as" "as?" "by" "catch" "class" "companion" "constructor" "do" "dynamic"
  "else" "finally" "for" "fun" "if" "import" "in" "!in" "init" "interface"
  "is" "!is" "object" "package" "return" "return@" "super" "super@" "this"
  "this@" "throw" "try" "typealias" "val" "var" "when" "where" "while"
] @r5.font-lock-keyword-face
(getter "get" @r5.font-lock-keyword-face)
(setter "set" @r5.font-lock-keyword-face)
[
  (class_modifier)
  (function_modifier)
  (property_modifier)
  (visibility_modifier)
  (inheritance_modifier)
  (member_modifier)
  (parameter_modifier)
  (reification_modifier)
  (platform_modifier)
  (variance_modifier)
] @r5.font-lock-keyword-face
(type_modifiers "suspend" @r5.font-lock-keyword-face)
(context_parameters "context" @r5.font-lock-keyword-face)
((identifier) @r5.font-lock-keyword-face
 (#any-of? @r5.font-lock-keyword-face "break" "continue"))
