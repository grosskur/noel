;; Ruby. Interpolations interrupt a string's face.
(comment) @r1.font-lock-comment-delimiter-face.first
(comment) @r2.font-lock-comment-face
[
  "alias" "and" "begin" "break" "case" "class" "def" "defined?" "do"
  "else" "elsif" "end" "ensure" "for" "if" "in" "module" "next" "not"
  "or" "redo" "rescue" "retry" "return" "then" "undef" "unless"
  "until" "when" "while" "yield" (self) (super)
] @r2.font-lock-keyword-face
[(integer) (float) (rational) (complex)] @r2.font-lock-number-face
[(true) (false) (nil) (simple_symbol) (hash_key_symbol) (delimited_symbol)
  (bare_symbol)] @r3.font-lock-constant-face
(constant) @r2.font-lock-type-face
[(class_variable) (instance_variable) (global_variable)] @r2.font-lock-variable-use-face
(method name: (_) @r1.font-lock-function-name-face)
(singleton_method name: (_) @r1.font-lock-function-name-face)
(method_parameters (identifier) @r2.font-lock-variable-name-face)
(block_parameters (identifier) @r2.font-lock-variable-name-face)
(lambda_parameters (identifier) @r2.font-lock-variable-name-face)
(exception_variable (identifier) @r2.font-lock-variable-name-face)
(assignment left: (identifier) @r2.font-lock-variable-name-face)
((identifier) @r3.font-lock-builtin-face
 (#any-of? @r3.font-lock-builtin-face
   "attr_accessor" "attr_reader" "attr_writer" "extend" "include" "prepend"
   "private" "public" "protected" "module_function" "require" "require_relative"
   "load" "puts" "print" "printf" "p" "raise" "fail" "warn" "exit" "abort"
   "loop" "proc" "lambda" "catch" "throw" "eval" "yield_self" "binding"))
(escape_sequence) @r2.font-lock-escape-face
(interpolation ["#{" "}"] @r3.font-lock-misc-punctuation-face)
(interpolation) @r4.nil
[(string) (subshell) (string_array) (heredoc_body) (heredoc_beginning)
  (character)] @r5.font-lock-string-face
(regex) @r5.font-lock-regexp-face
