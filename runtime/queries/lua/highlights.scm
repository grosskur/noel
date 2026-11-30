;; Highlight query for Lua, noel's own, written against tree-sitter-lua's
;; node types to give the faces the oracle Emacs's lua-ts-mode shows
;; (tests/highlight/emacs/inventory.lua.json). Captures are ranked
;; (crates/noel-syntax/src/ranked.rs): a character shows the face of the
;; lowest rank over it. lua-ts-mode's rules don't override, so its earlier
;; ones rank lower here. Its brackets, delimiters, operators, calls,
;; properties and escapes are past the default font-lock level and have
;; no face.

;; A declaration with an attribute, `local x <const>, y`: all its names
;; and attributes. A label, with its colons, and the literals.
(variable_list attribute: (attribute)) @r1.font-lock-constant-face
[(label_statement) (true) (false) (nil)] @r1.font-lock-constant-face

;; The standard library's names, wherever they are names: a field's, a
;; method's or a variable's too.
((identifier) @r2.font-lock-builtin-face
 (#any-of? @r2.font-lock-builtin-face
   "assert" "bit32" "collectgarbage" "coroutine" "debug" "dofile" "error"
   "getmetatable" "io" "ipairs" "load" "loadfile" "math" "next" "os"
   "package" "pairs" "pcall" "print" "rawequal" "rawget" "rawlen" "rawset"
   "require" "select" "setmetatable" "string" "table" "tonumber"
   "tostring" "type" "utf8" "warn" "xpcall" "_G" "_VERSION"
   "close" "flush" "lines" "read" "seek" "setvbuf" "write"))

(number) @r3.font-lock-number-face

[
  "and" "do" "else" "elseif" "end" "for" "function" "goto" "if" "in"
  "local" "not" "or" "repeat" "return" "then" "until" "while"
  (break_statement)
] @r4.font-lock-keyword-face
(goto_statement (identifier) @r4.font-lock-constant-face)

(string) @r5.font-lock-string-face

;; A comment's dashes, however many, apart from its text.
(comment) @r6.font-lock-comment-delimiter-face.dashes
[(comment) (hash_bang_line)] @r6.font-lock-comment-face

;; The names of functions: declared, or what a function is assigned to,
;; every name of an assignment that has one among its values.
(function_declaration (identifier) @r7.font-lock-function-name-face)
(function_declaration
  (dot_index_expression field: (identifier) @r7.font-lock-function-name-face))
(function_declaration
  (method_index_expression method: (identifier) @r7.font-lock-function-name-face))
(assignment_statement
  (variable_list (identifier) @r7.font-lock-function-name-face)
  (expression_list value: (function_definition)))
(assignment_statement
  (variable_list
    (dot_index_expression field: (identifier) @r7.font-lock-function-name-face))
  (expression_list value: (function_definition)))
(field
  name: (identifier) @r7.font-lock-function-name-face
  value: (function_definition))

;; What is assigned to or declared, a loop's variables included: a name,
;; or the last one of `a.b.c` or `a[b]`.
(variable_list (identifier) @r8.font-lock-variable-name-face)
(variable_list
  (bracket_index_expression field: (identifier) @r8.font-lock-variable-name-face))
(variable_list
  (dot_index_expression field: (identifier) @r8.font-lock-variable-name-face))
(for_numeric_clause name: (identifier) @r8.font-lock-variable-name-face)
