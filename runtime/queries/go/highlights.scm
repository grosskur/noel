;; Highlight queries for go, vendored by `just sync-queries`.
;; gmacs's edits are in highlights.patch next to this file.

;; From tree-sitter-go 0.25.0, queries/highlights.scm.

; gmacs: the later pattern wins, so the general identifier patterns come
; first.

; Identifiers

(type_identifier) @type
(field_identifier) @property
(identifier) @variable

; gmacs: as go-mode does, show a qualified type (`time.Time`) as one
; type, parameter and variable names where they are declared, and
; constant names.

(qualified_type) @type

(parameter_declaration
  name: (identifier) @variable.parameter)

(variadic_parameter_declaration
  name: (identifier) @variable.parameter)

(short_var_declaration
  left: (expression_list
    (identifier) @variable.definition))

(var_spec
  name: (identifier) @variable.definition)

(range_clause
  left: (expression_list
    (identifier) @variable.definition))

(type_switch_statement
  alias: (expression_list
    (identifier) @variable.definition))

(receive_statement
  left: (expression_list
    (identifier) @variable.definition))

(const_spec
  name: (identifier) @constant)

; `case nil:` in a type switch.
((type_identifier) @constant.builtin
  (#eq? @constant.builtin "nil"))

; Function calls

(call_expression
  function: (identifier) @function)

(call_expression
  function: (identifier) @function.builtin
  (#match? @function.builtin "^(append|cap|close|complex|copy|delete|imag|len|make|new|panic|print|println|real|recover)$"))

(call_expression
  function: (selector_expression
    field: (field_identifier) @function.method))

; Function definitions

(function_declaration
  name: (identifier) @function)

(method_declaration
  name: (field_identifier) @function.method)

; Operators

[
  "--"
  "-"
  "-="
  ":="
  "!"
  "!="
  "..."
  "*"
  "*"
  "*="
  "/"
  "/="
  "&"
  "&&"
  "&="
  "%"
  "%="
  "^"
  "^="
  "+"
  "++"
  "+="
  "<-"
  "<"
  "<<"
  "<<="
  "<="
  "="
  "=="
  ">"
  ">="
  ">>"
  ">>="
  "|"
  "|="
  "||"
  "~"
] @operator

; Keywords

[
  "break"
  "case"
  "chan"
  "const"
  "continue"
  "default"
  "defer"
  "else"
  "fallthrough"
  "for"
  "func"
  "go"
  "goto"
  "if"
  "import"
  "interface"
  "map"
  "package"
  "range"
  "return"
  "select"
  "struct"
  "switch"
  "type"
  "var"
] @keyword

; Literals

[
  (interpreted_string_literal)
  (raw_string_literal)
  (rune_literal)
] @string

(escape_sequence) @escape

[
  (int_literal)
  (float_literal)
  (imaginary_literal)
] @number

[
  (true)
  (false)
  (nil)
  (iota)
] @constant.builtin

(comment) @comment
