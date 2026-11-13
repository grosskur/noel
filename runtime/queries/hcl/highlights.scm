;; Highlight queries for HCL and Terraform, written for noel (the
;; tree-sitter-hcl crate ships none). The later pattern wins for the same
;; node.

(comment) @comment

; Literals

[
  (string_lit)
  (quoted_template)
  (heredoc_template)
] @string

(numeric_lit) @number
(bool_lit) @boolean
(null_lit) @constant.builtin

; Blocks: `terraform {`, and `resource "aws_instance" "web" {`.

(block
  (identifier) @type)

(block
  (identifier) @function
  (string_lit))

; Attributes and object keys: `ami = ...`, `{ Name = ... }`.

(attribute
  (identifier) @variable.definition)

(object_elem
  key: (expression
         (variable_expr
           (identifier) @variable.definition)))

; Expressions

(function_call
  (identifier) @function.call)

(get_attr
  (identifier) @property)

[
  "for"
  "in"
  "if"
  "else"
  "endif"
  "endfor"
] @keyword

(template_interpolation) @embedded

[
  (template_interpolation_start)
  (template_interpolation_end)
  (template_directive_start)
  (template_directive_end)
] @punctuation.special

[
  "!"
  "!="
  "%"
  "&&"
  "*"
  "+"
  "-"
  "/"
  "<"
  "<="
  "=="
  ">"
  ">="
  "||"
  "?"
  ":"
  "=>"
  "="
] @operator

[
  "("
  ")"
  "["
  "]"
  "{"
  "}"
] @punctuation.bracket

[
  "."
  ","
  ".*"
  "[*]"
] @punctuation.delimiter
