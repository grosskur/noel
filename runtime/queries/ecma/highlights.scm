;; Highlight query for what JavaScript, TypeScript and TSX share, noel's
;; own, written against their grammars' node types to give the faces the
;; oracle Emacs's typescript-ts-mode shows (tests/highlight/emacs/
;; queue.ts.json). typescript/highlights.scm and tsx/highlights.scm add
;; to it. Captures are ranked (crates/noel-syntax/src/ranked.rs): a
;; character shows the face of the lowest rank over it.
;;
;; - r1: comments.
;; - r2: what interpolations in template strings are made of.
;; - r3: strings and regexps.
;; - r4: names where they are declared.
;; - r5: names where they are used: in capitals, constructed, and in
;;   arguments, member accesses and interpolations.
;; - r6: everything else: keywords, types, literals.

(comment) @r1.font-lock-comment-face

;; Template strings: their text, and the `${` and `}` around the code in
;; them, which is highlighted as code.
(template_substitution ["${" "}"] @r2.font-lock-misc-punctuation-face)
(template_substitution (identifier) @r5.font-lock-variable-use-face)
(template_string ["`" (string_fragment)] @r3.font-lock-string-face)
(escape_sequence) @r2.font-lock-escape-face
(string) @r3.font-lock-string-face
(regex) @r3.font-lock-regexp-face

;; Declarations.
(function_declaration name: (identifier) @r4.font-lock-function-name-face)
(function_expression name: (identifier) @r4.font-lock-function-name-face)
(method_definition name: (_) @r4.font-lock-function-name-face)
(variable_declarator
  name: (identifier) @r4.font-lock-function-name-face
  value: [(arrow_function) (function_expression)])
(variable_declarator name: (identifier) @r4.font-lock-variable-name-face)
(catch_clause parameter: (identifier) @r4.font-lock-variable-name-face)
(import_specifier alias: (identifier) @r4.font-lock-variable-name-face)
(import_specifier name: (identifier) @r4.font-lock-variable-name-face !alias)
(import_clause (identifier) @r4.font-lock-variable-name-face)
(namespace_import (identifier) @r4.font-lock-variable-name-face)
(pair key: [(property_identifier) (string)] @r4.font-lock-property-use-face)
(object (shorthand_property_identifier) @r4.font-lock-property-use-face)

;; Variables that patterns bind.
(object_pattern (shorthand_property_identifier_pattern) @r4.font-lock-variable-name-face)
(object_assignment_pattern
  left: (shorthand_property_identifier_pattern) @r4.font-lock-variable-name-face)
(array_pattern (identifier) @r4.font-lock-variable-name-face)
(for_in_statement left: (identifier) @r4.font-lock-variable-name-face)

;; Classes constructed or extended are types (the first pattern for a
;; node wins within a rank).
(new_expression constructor: (identifier) @r5.font-lock-type-face)
(extends_clause value: (identifier) @r5.font-lock-type-face)

;; Names written in capitals are constants, in the code that uses them,
;; and so is `console`; other capitalized names whose members are used are
;; types.
((identifier) @r5.font-lock-constant-face
 (#match? @r5.font-lock-constant-face "^[A-Z_][A-Z0-9_]*$"))
((identifier) @r5.font-lock-constant-face (#eq? @r5.font-lock-constant-face "console"))
((member_expression object: (identifier) @r5.font-lock-type-face)
 (#match? @r5.font-lock-type-face "^[A-Z]"))

;; Variables used as arguments, as values in objects, and as the
;; objects of member accesses.
(arguments (identifier) @r5.font-lock-variable-use-face)
(pair value: (identifier) @r5.font-lock-variable-use-face)
(member_expression object: (identifier) @r5.font-lock-variable-use-face)
(member_expression object: (non_null_expression (identifier) @r5.font-lock-variable-use-face))

;; Literals.
(number) @r6.font-lock-number-face
[(true) (false) (null) (undefined)] @r6.font-lock-constant-face
[(this) (super)] @r6.font-lock-keyword-face

;; Keywords, and the operators written as words.
[
  "as" "async" "await" "break" "case" "catch" "class" "const" "continue"
  "debugger" "default" "delete" "do" "else" "export" "extends" "finally"
  "for" "from" "function" "get" "if" "import" "in" "instanceof" "let"
  "new" "of" "return" "set" "static" "switch" "throw" "try" "typeof" "var"
  "void" "while" "with" "yield"
] @r6.font-lock-keyword-face
(unary_expression operator: "!" @r6.font-lock-keyword-face)
(non_null_expression "!" @r6.font-lock-keyword-face)
