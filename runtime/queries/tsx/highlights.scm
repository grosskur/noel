;; Highlight queries for tsx, vendored by `just sync-queries`.
;; gmacs's edits are in highlights.patch next to this file.

;; From tree-sitter-javascript 0.25.0, queries/highlights.scm.

; Variables
;----------

(identifier) @variable

; gmacs: variables where they are declared, as js-mode and
; typescript-mode show them.

(variable_declarator
  name: (identifier) @variable.definition)

(variable_declarator
  name: (array_pattern
    (identifier) @variable.definition))

(variable_declarator
  name: (object_pattern
    (shorthand_property_identifier_pattern) @variable.definition))

; Properties
;-----------

(property_identifier) @property

; Function and method definitions
;--------------------------------

(function_expression
  name: (identifier) @function)
(function_declaration
  name: (identifier) @function)
(method_definition
  name: (property_identifier) @function.method)

(pair
  key: (property_identifier) @function.method
  value: [(function_expression) (arrow_function)])

(assignment_expression
  left: (member_expression
    property: (property_identifier) @function.method)
  right: [(function_expression) (arrow_function)])

(variable_declarator
  name: (identifier) @function
  value: [(function_expression) (arrow_function)])

(assignment_expression
  left: (identifier) @function
  right: [(function_expression) (arrow_function)])

; Function and method calls
;--------------------------

(call_expression
  function: (identifier) @function)

(call_expression
  function: (member_expression
    property: (property_identifier) @function.method))

; Special identifiers
;--------------------

; gmacs: no guessing at constructors and constants from capitals, which
; hid function names and made constants busier than in Emacs. The class
; after `new` is a type.

(new_expression
  constructor: (identifier) @type)

((identifier) @variable.builtin
 (#match? @variable.builtin "^(arguments|module|console|window|document)$"))

((identifier) @function.builtin
 (#eq? @function.builtin "require"))

; Literals
;---------

; gmacs: keywords, as in Emacs.
(this) @keyword
(super) @keyword

[
  (true)
  (false)
  (null)
  (undefined)
] @constant.builtin

(comment) @comment

[
  (string)
  (template_string)
] @string

(regex) @string.special
(number) @number

; Tokens
;-------

[
  ";"
  (optional_chain)
  "."
  ","
] @punctuation.delimiter

[
  "-"
  "--"
  "-="
  "+"
  "++"
  "+="
  "*"
  "*="
  "**"
  "**="
  "/"
  "/="
  "%"
  "%="
  "<"
  "<="
  "<<"
  "<<="
  "="
  "=="
  "==="
  "!"
  "!="
  "!=="
  "=>"
  ">"
  ">="
  ">>"
  ">>="
  ">>>"
  ">>>="
  "~"
  "^"
  "&"
  "|"
  "^="
  "&="
  "|="
  "&&"
  "||"
  "??"
  "&&="
  "||="
  "??="
] @operator

[
  "("
  ")"
  "["
  "]"
  "{"
  "}"
]  @punctuation.bracket

(template_substitution
  "${" @punctuation.special
  "}" @punctuation.special) @embedded

[
  "as"
  "async"
  "await"
  "break"
  "case"
  "catch"
  "class"
  "const"
  "continue"
  "debugger"
  "default"
  "delete"
  "do"
  "else"
  "export"
  "extends"
  "finally"
  "for"
  "from"
  "function"
  "get"
  "if"
  "import"
  "in"
  "instanceof"
  "let"
  "new"
  "of"
  "return"
  "set"
  "static"
  "switch"
  "target"
  "throw"
  "try"
  "typeof"
  "var"
  "void"
  "while"
  "with"
  "yield"
] @keyword

;; From tree-sitter-javascript 0.25.0, queries/highlights-jsx.scm.

(jsx_opening_element (identifier) @tag (#match? @tag "^[a-z][^.]*$"))
(jsx_closing_element (identifier) @tag (#match? @tag "^[a-z][^.]*$"))
(jsx_self_closing_element (identifier) @tag (#match? @tag "^[a-z][^.]*$"))

; gmacs: attribute names are properties, not attributes like Rust's
; `#[...]`.
(jsx_attribute (property_identifier) @property)
(jsx_opening_element (["<" ">"]) @punctuation.bracket)
(jsx_closing_element (["</" ">"]) @punctuation.bracket)
(jsx_self_closing_element (["<" "/>"]) @punctuation.bracket)

;; From tree-sitter-typescript 0.23.2, queries/highlights.scm.

; Types

(type_identifier) @type

; gmacs: typescript-mode shows predefined types and literals as keywords,
; and doesn't guess at types from capitals.
(predefined_type) @keyword

[
  (true)
  (false)
  (null)
] @keyword

(type_arguments
  "<" @punctuation.bracket
  ">" @punctuation.bracket)

; Variables

(required_parameter (identifier) @variable.parameter)
(optional_parameter (identifier) @variable.parameter)

; gmacs: `x => ...`.
(arrow_function
  parameter: (identifier) @variable.parameter)

; Keywords

[ "abstract"
  "declare"
  "enum"
  "export"
  "implements"
  "interface"
  "keyof"
  "namespace"
  "private"
  "protected"
  "public"
  "type"
  "readonly"
  "override"
  "satisfies"
] @keyword

; gmacs: as in typescript-mode.
"=>" @keyword

; gmacs: typescript-mode shows a template's substitutions as part of the
; string, rather than as embedded code.
(template_substitution) @string

; gmacs: as in typescript-mode.
(enum_declaration
  name: (identifier) @type)

(extends_clause
  value: (identifier) @type)

(method_definition
  name: (property_identifier) @keyword
  (#eq? @keyword "constructor"))
