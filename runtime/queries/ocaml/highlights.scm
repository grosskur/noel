;; OCaml (.ml and .mli).
((comment) @r1.font-lock-doc-face
 (#match? @r1.font-lock-doc-face "^\\(\\*\\*([^*]|\\*[^)])"))
[(comment) (line_number_directive) (directive)] @r2.font-lock-comment-face
[
  "and"
  "as"
  "assert"
  "begin"
  "class"
  "constraint"
  "do"
  "done"
  "downto"
  "effect"
  "else"
  "end"
  "exception"
  "external"
  "for"
  "fun"
  "function"
  "functor"
  "if"
  "in"
  "include"
  "inherit"
  "initializer"
  "lazy"
  "let"
  "match"
  "method"
  "mod"
  "module"
  "mutable"
  "new"
  "nonrec"
  "object"
  "of"
  "open"
  "private"
  "rec"
  "sig"
  "struct"
  "then"
  "to"
  "try"
  "type"
  "val"
  "virtual"
  "when"
  "while"
  "with"
] @r1.font-lock-keyword-face
(value_definition [(let_operator) (let_and_operator)] @r1.font-lock-keyword-face)
(match_expression (match_operator) @r1.font-lock-keyword-face)
(attribute_id) @r1.font-lock-preprocessor-face
(boolean) @r2.font-lock-constant-face
[(number) (signed_number)] @r2.font-lock-number-face
(escape_sequence) @r1.font-lock-escape-face
(conversion_specification) @r1.font-lock-escape-face
[(string) (quoted_string) (character)] @r3.font-lock-string-face
(let_binding pattern: (value_name) @r1.font-lock-function-name-face (parameter))
(let_binding
  pattern: (value_name) @r1.font-lock-function-name-face
  body: [(fun_expression) (function_expression)])
(let_binding pattern: (value_name) @r2.font-lock-variable-name-face)
(value_specification (value_name) @r1.font-lock-function-name-face)
(external (value_name) @r1.font-lock-function-name-face)
(method_name) @r1.font-lock-function-name-face
(application_expression function: (value_path (value_name) @r2.font-lock-function-call-face))
[(module_name) (module_type_name)] @r2.font-lock-type-face
[(type_constructor) (class_name) (class_type_name) (type_variable)] @r2.font-lock-type-face
[(constructor_name) (tag)] @r2.font-lock-constant-face
[(label_name) (field_name) (instance_variable_name)] @r2.font-lock-property-name-face
(value_pattern) @r2.font-lock-variable-name-face
[
  (prefix_operator)
  (sign_operator)
  (pow_operator)
  (mult_operator)
  (add_operator)
  (concat_operator)
  (rel_operator)
  (and_operator)
  (or_operator)
  (assign_operator)
  (hash_operator)
  (indexing_operator)
] @r3.font-lock-operator-face
