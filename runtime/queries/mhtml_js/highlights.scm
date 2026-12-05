;; Highlight query for JavaScript embedded in mhtml-ts-mode, noel's own,
;; written against tree-sitter-javascript's node types to give the faces
;; the oracle Emacs's mhtml-ts-mode shows at its default level (design
;; §15.4). Because mhtml-ts-mode merges the feature lists of html, js and
;; css, the `property`, `function`, `operator` and `bracket` features are
;; active alongside js-ts-mode's default ones (everything but `delimiter`).
;; Ranks start at r10 so mhtml_jsdoc's overriding captures (r0..r4) win
;; over `(comment)` here.

;; Escapes override strings and template strings.
(escape_sequence) @r10.font-lock-escape-face

;; Template string literal parts and interpolation braces override.
(template_substitution ["${" "}"] @r11.font-lock-misc-punctuation-face)
(template_string ["`" (string_fragment)] @r11.font-lock-string-face)

;; Comments (no `.unfaced` so JSDoc captures r0..r4 override parts of a
;; single-line doc comment without suppressing `font-lock-comment-face`
;; on the surrounding `/**` and `*/`).
[(comment) (hash_bang_line)] @r12.font-lock-comment-face

;; Constants.
((identifier) @r13.font-lock-constant-face.unfaced
 (#match? @r13.font-lock-constant-face.unfaced "^[A-Z_][0-9A-Z_]*$"))
[(true) (false) (null)] @r13.font-lock-constant-face.unfaced

;; Keywords.
[
  "as" "async" "await" "break" "case" "catch" "class" "const" "continue"
  "debugger" "default" "delete" "do" "else" "export" "extends" "finally"
  "for" "from" "function" "get" "if" "import" "in" "instanceof" "let"
  "new" "of" "return" "set" "static" "switch" "throw" "try" "typeof"
  "using" "var" "void" "while" "with" "yield"
] @r14.font-lock-keyword-face.unfaced
[(this) (super)] @r14.font-lock-keyword-face.unfaced

;; Strings and regex literals.
(regex) @r15.font-lock-regexp-face.unfaced
(string) @r15.font-lock-string-face.unfaced

;; Definitions.
(class name: (identifier) @r16.font-lock-type-face.unfaced)
(class_declaration name: (identifier) @r16.font-lock-type-face.unfaced)
(function_declaration name: (identifier) @r16.font-lock-function-name-face.unfaced)
(method_definition name: (property_identifier) @r16.font-lock-function-name-face.unfaced)
(formal_parameters (identifier) @r16.font-lock-variable-name-face.unfaced)
(formal_parameters (array_pattern (identifier) @r16.font-lock-variable-name-face.unfaced))
(formal_parameters (object_pattern (shorthand_property_identifier_pattern) @r16.font-lock-variable-name-face.unfaced))
(variable_declarator name: (identifier) @r16.font-lock-variable-name-face.unfaced)
(variable_declarator name: (array_pattern (identifier) @r16.font-lock-variable-name-face.unfaced))
(variable_declarator name: (object_pattern (shorthand_property_identifier_pattern) @r16.font-lock-variable-name-face.unfaced))
(import_clause (identifier) @r16.font-lock-variable-name-face.unfaced)
(import_clause (named_imports (import_specifier alias: (identifier) @r16.font-lock-variable-name-face.unfaced)))
(import_clause (named_imports (import_specifier !alias name: (identifier) @r16.font-lock-variable-name-face.unfaced)))
(import_clause (namespace_import (identifier) @r16.font-lock-variable-name-face.unfaced))

;; Assignment targets.
(assignment_expression left: (identifier) @r17.font-lock-variable-use-face.unfaced)
(assignment_expression left: (member_expression object: (identifier) @r17.font-lock-variable-use-face.unfaced))
(assignment_expression left: (member_expression object: (member_expression object: (identifier) @r17.font-lock-variable-use-face.unfaced)))
(assignment_expression left: (member_expression property: (property_identifier) @r17.font-lock-property-use-face.unfaced))
(assignment_expression left: (member_expression object: (member_expression property: (property_identifier) @r17.font-lock-property-use-face.unfaced)))
(assignment_expression left: (array_pattern (identifier) @r17.font-lock-variable-use-face.unfaced))
(assignment_expression left: (object_pattern (shorthand_property_identifier_pattern) @r17.font-lock-variable-use-face.unfaced))

;; Calls.
(call_expression function: (identifier) @r18.font-lock-function-call-face.unfaced)
(call_expression function: (member_expression property: (property_identifier) @r18.font-lock-function-call-face.unfaced))

;; JSX.
(jsx_opening_element name: (_) @r19.font-lock-function-call-face.unfaced)
(jsx_closing_element name: (_) @r19.font-lock-function-call-face.unfaced)
(jsx_self_closing_element name: (_) @r19.font-lock-function-call-face.unfaced)
(jsx_attribute (property_identifier) @r19.font-lock-constant-face.unfaced)

;; Properties.
(property_identifier) @r20.font-lock-property-use-face.unfaced
(pair value: (identifier) @r20.font-lock-variable-use-face.unfaced)
(shorthand_property_identifier) @r20.font-lock-property-use-face.unfaced

;; Numbers.
(number) @r21.font-lock-number-face.unfaced
((identifier) @r21.font-lock-number-face.unfaced
 (#match? @r21.font-lock-number-face.unfaced "^(NaN|Infinity)$"))

;; Operators and brackets.
[
  "=" "+=" "-=" "*=" "/=" "%=" "**=" "<<=" ">>=" ">>>="
  "&=" "^=" "|=" "&&=" "||=" "??=" "==" "!=" "===" "!=="
  "<" "<=" ">" ">=" "+" "-" "*" "/" "%" "++" "--" "**"
  "&" "|" "^" "~" "<<" ">>" ">>>" "&&" "||" "!"
] @r22.font-lock-operator-face.unfaced
(ternary_expression ["?" ":"] @r22.font-lock-operator-face.unfaced)
["(" ")" "[" "]" "{" "}"] @r23.font-lock-bracket-face.unfaced
