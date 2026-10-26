;; Highlight queries for rust, vendored by `just sync-queries`.
;; gmacs's edits are in highlights.patch next to this file.

;; From tree-sitter-rust 0.24.2, queries/highlights.scm.

; Identifiers

(type_identifier) @type
(primitive_type) @type.builtin
(field_identifier) @property

; Identifier conventions

; gmacs: capitalized names are types or enum variants, as rust-mode shows
; them, and all-caps names are constants. (The later pattern wins, and
; upstream's constant pattern had a stray quote.)
((identifier) @type
 (#match? @type "^[A-Z]"))

((identifier) @constant
 (#match? @constant "^[A-Z][A-Z\\d_]+$"))

; gmacs: module names, as rust-mode shows them.
(scoped_identifier
  path: (identifier) @module)
(scoped_identifier
  path: (scoped_identifier
    name: (identifier) @module))
(scoped_type_identifier
  path: (identifier) @module)
(scoped_type_identifier
  path: (scoped_identifier
    name: (identifier) @module))
(scoped_use_list
  path: (identifier) @module)
(scoped_use_list
  path: (scoped_identifier
    name: (identifier) @module))
(mod_item
  name: (identifier) @module)

; Assume that uppercase names in paths are types
((scoped_identifier
  path: (identifier) @type)
 (#match? @type "^[A-Z]"))
((scoped_identifier
  path: (scoped_identifier
    name: (identifier) @type))
 (#match? @type "^[A-Z]"))
((scoped_type_identifier
  path: (identifier) @type)
 (#match? @type "^[A-Z]"))
((scoped_type_identifier
  path: (scoped_identifier
    name: (identifier) @type))
 (#match? @type "^[A-Z]"))

; gmacs: no pattern for constructors in struct patterns, which have no
; face here; they are types, as in rust-mode.

; Function calls

; gmacs: calls, which rust-mode leaves alone, are function.call.

(call_expression
  function: (identifier) @function.call)
(call_expression
  function: (field_expression
    field: (field_identifier) @function.method.call))
(call_expression
  function: (scoped_identifier
    "::"
    name: (identifier) @function.call))

(generic_function
  function: (identifier) @function.call)
(generic_function
  function: (scoped_identifier
    name: (identifier) @function.call))
(generic_function
  function: (field_expression
    field: (field_identifier) @function.method.call))

; gmacs: `Some(x)` and `PushError::TooLong(x)` construct enum variants.
((call_expression
  function: (identifier) @type)
 (#match? @type "^[A-Z]"))
((call_expression
  function: (scoped_identifier
    name: (identifier) @type))
 (#match? @type "^[A-Z]"))

(macro_invocation
  macro: (identifier) @function.macro
  "!" @function.macro)

; Function definitions

(function_item (identifier) @function)
(function_signature_item (identifier) @function)

; gmacs: names where they are declared, as rust-mode shows them.

(let_declaration
  pattern: (identifier) @variable.definition)
(let_declaration
  pattern: (tuple_pattern
    (identifier) @variable.definition))
(for_expression
  pattern: (identifier) @variable.definition)
(const_item
  name: (identifier) @variable.definition)
(static_item
  name: (identifier) @variable.definition)
(field_declaration
  name: (field_identifier) @variable.definition)
(enum_variant
  name: (identifier) @type)

(line_comment) @comment
(block_comment) @comment

(line_comment (doc_comment)) @comment.documentation
(block_comment (doc_comment)) @comment.documentation

"(" @punctuation.bracket
")" @punctuation.bracket
"[" @punctuation.bracket
"]" @punctuation.bracket
"{" @punctuation.bracket
"}" @punctuation.bracket

(type_arguments
  "<" @punctuation.bracket
  ">" @punctuation.bracket)
(type_parameters
  "<" @punctuation.bracket
  ">" @punctuation.bracket)

"::" @punctuation.delimiter
":" @punctuation.delimiter
"." @punctuation.delimiter
"," @punctuation.delimiter
";" @punctuation.delimiter

(parameter (identifier) @variable.parameter)

; gmacs: rust-mode shows lifetimes as variable names.
(lifetime (identifier) @variable.parameter)

"as" @keyword
"async" @keyword
"await" @keyword
"break" @keyword
"const" @keyword
"continue" @keyword
"default" @keyword
"dyn" @keyword
"else" @keyword
"enum" @keyword
"extern" @keyword
"fn" @keyword
"for" @keyword
"gen" @keyword
"if" @keyword
"impl" @keyword
"in" @keyword
"let" @keyword
"loop" @keyword
"macro_rules!" @keyword
"match" @keyword
"mod" @keyword
"move" @keyword
"pub" @keyword
"raw" @keyword
"ref" @keyword
"return" @keyword
"static" @keyword
"struct" @keyword
"trait" @keyword
"type" @keyword
"union" @keyword
"unsafe" @keyword
"use" @keyword
"where" @keyword
"while" @keyword
"yield" @keyword
(crate) @keyword
(mutable_specifier) @keyword
(use_list (self) @keyword)
(scoped_use_list (self) @keyword)
(scoped_identifier (self) @keyword)
(super) @keyword

; gmacs: `self`, `true` and `false` are keywords and numbers have no face,
; as in rust-mode.
(self) @keyword

(char_literal) @string
(string_literal) @string
(raw_string_literal) @string

(boolean_literal) @keyword
(integer_literal) @number
(float_literal) @number

(escape_sequence) @escape

(attribute_item) @attribute
(inner_attribute_item) @attribute

; gmacs: an attribute is all one face, as in rust-mode, so the names in
; it are attributes too.
(attribute
  (token_tree
    (identifier) @attribute))
(attribute
  (token_tree
    (token_tree
      (identifier) @attribute)))

; gmacs: a macro call in another macro's arguments, which are only
; tokens.
(token_tree
  (identifier) @function.macro
  .
  "!" @function.macro)

"*" @operator
"&" @operator
"'" @operator
