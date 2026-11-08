;; Highlight query for Python, noel's own, written against
;; tree-sitter-python's node types to give the faces the oracle Emacs's
;; python-ts-mode shows. Captures are ranked (crates/noel-syntax/src/
;; ranked.rs): a character shows the face of the lowest rank over it.

(comment) @r1.font-lock-comment-face

;; Strings, a module's, class's or function's first statement as its
;; docstring, and the braces of an f-string's interpolations, whose code
;; is highlighted as code.
(interpolation ["{" "}"] @r2.font-lock-misc-punctuation-face)
(escape_sequence) @r2.font-lock-escape-face
;; A string's face starts at its quote, after a prefix such as `f`.
(module . (expression_statement (string (string_start) @r3.font-lock-doc-face.quoted)))
(module . (expression_statement (string [(string_content) (string_end)] @r3.font-lock-doc-face)))
(block . (expression_statement (string (string_start) @r3.font-lock-doc-face.quoted)))
(block . (expression_statement (string [(string_content) (string_end)] @r3.font-lock-doc-face)))
(string (string_start) @r4.font-lock-string-face.quoted)
(string [(string_content) (string_end)] @r4.font-lock-string-face)

;; Decorators, and `self`.
(decorator "@" @r5.font-lock-type-face)
(decorator [(identifier) (attribute)] @r5.font-lock-type-face.identifiers)
(decorator (call function: (_) @r5.font-lock-type-face.identifiers))
((identifier) @r5.font-lock-keyword-face (#eq? @r5.font-lock-keyword-face "self"))

;; Definitions.
(class_definition name: (identifier) @r5.font-lock-type-face)
(function_definition name: (identifier) @r5.font-lock-function-name-face)
(class_definition superclasses: (argument_list (identifier) @r5.font-lock-type-face))

;; Names in capitals assigned are constants; capitalized names with
;; lowercase letters, as classes' are, are types.
((assignment left: (identifier) @r5.font-lock-constant-face)
 (#match? @r5.font-lock-constant-face "^[A-Z_][A-Z0-9_]*$"))
((identifier) @r5.font-lock-type-face
 (#match? @r5.font-lock-type-face "^[A-Z][A-Za-z0-9_]*[a-z]"))

;; Variables where they are bound: assignments, loops and parameters.
(assignment left: (identifier) @r6.font-lock-variable-name-face)
;; An attribute assigned to directly, not in a tuple or with `+=`.
(assignment left: (attribute attribute: (identifier) @r6.font-lock-variable-name-face))
(augmented_assignment left: (identifier) @r6.font-lock-variable-name-face)
(pattern_list (identifier) @r6.font-lock-variable-name-face)
(for_statement left: (identifier) @r6.font-lock-variable-name-face)
(for_in_clause left: (identifier) @r6.font-lock-variable-name-face)
(parameters (identifier) @r6.font-lock-variable-name-face)
(lambda_parameters (identifier) @r6.font-lock-variable-name-face)
(named_expression name: (identifier) @r6.font-lock-variable-name-face)
(typed_parameter (identifier) @r6.font-lock-variable-name-face)
(parameters (default_parameter name: (identifier) @r6.font-lock-variable-name-face))
(typed_default_parameter name: (identifier) @r6.font-lock-variable-name-face)
(import_from_statement name: (dotted_name (identifier) @r6.font-lock-variable-name-face))

;; Types: in annotations, what isinstance and issubclass test for, and
;; the exceptions caught; and calls to the built-in functions, not the
;; built-in classes.
(type (identifier) @r6.font-lock-type-face)
(type (_ (identifier) @r6.font-lock-type-face))
(except_clause value: (identifier) @r6.font-lock-type-face)
(as_pattern (identifier) @r6.font-lock-type-face . "as")
((call
   function: (identifier) @_f
   arguments: (argument_list (_) . (identifier) @r6.font-lock-type-face))
 (#any-of? @_f "isinstance" "issubclass"))
((call function: (identifier) @r6.font-lock-builtin-face)
 (#any-of? @r6.font-lock-builtin-face
   "abs" "all" "any" "ascii" "bin" "breakpoint" "callable" "chr"
   "classmethod" "compile" "delattr" "dir" "divmod" "enumerate" "eval"
   "exec" "filter" "format" "getattr" "globals" "hasattr" "hash" "help"
   "hex" "id" "input" "isinstance" "issubclass" "iter" "len" "locals" "map"
   "max" "min" "next" "object" "oct" "open" "ord" "pow" "print" "property"
   "repr" "reversed" "round" "setattr" "sorted" "staticmethod" "sum"
   "super" "type" "vars" "zip" "__import__"))

;; Literals.
[(integer) (float)] @r7.font-lock-number-face
[(true) (false) (none)] @r7.font-lock-constant-face

[
  "and" "as" "assert" "async" "await" "break" "case" "class" "continue"
  "def" "del" "elif" "else" "except" "finally" "for" "from" "global" "if"
  "import" "in" "is" "lambda" "match" "nonlocal" "not" "or" "pass" "raise"
  "return" "try" "while" "with" "yield"
] @r7.font-lock-keyword-face
