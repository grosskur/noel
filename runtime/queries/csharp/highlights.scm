;; Highlight query for C#, noel's own, written against tree-sitter-c-sharp's
;; node types to give the faces the oracle Emacs's csharp-ts-mode shows
;; (tests/highlight/emacs/Roster.cs.json). Captures are ranked
;; (crates/noel-syntax/src/ranked.rs): a character shows the face of the
;; lowest rank over it.
;;
;; csharp-ts-mode has rules that override what is there and rules that
;; take a node only if none of it has a face yet. The ones that override
;; rank lowest here, the later of them first; then the mode's first rules,
;; for names in expressions; then the rest in its order, each `.unfaced`:
;; the whole node or none of it. Its faces for calls outside member
;; accesses, brackets and delimiters are past the default level.

;; The preprocessor's lines. What a `#if` or `#elif` tests has a face only
;; when it is one name, and then `#if` has one too; an `#else` is in the
;; preprocessor's face with all it holds.
(preproc_if (identifier) @r1.font-lock-variable-use-face)
(preproc_elif (identifier) @r1.font-lock-variable-use-face)
(preproc_define (preproc_arg) @r1.font-lock-variable-use-face)
(preproc_region (preproc_arg) @r1.font-lock-variable-use-face)
(preproc_endregion (preproc_arg) @r1.font-lock-variable-use-face)
(preproc_if "#if" @r2.font-lock-preprocessor-face (identifier))
(preproc_elif "#elif" @r2.font-lock-preprocessor-face (identifier))
(preproc_define "#define" @r2.font-lock-preprocessor-face (preproc_arg))
[
  (preproc_else) (preproc_nullable) (preproc_pragma) (preproc_region)
  (preproc_endregion) "#endif"
] @r2.font-lock-preprocessor-face

;; Literals, and the escapes in strings.
[(integer_literal) (real_literal)] @r3.font-lock-number-face
[(null_literal) (boolean_literal)] @r3.font-lock-constant-face
(escape_sequence) @r4.font-lock-escape-face

;; An attribute with a plain name, and the brackets around it.
(attribute_list
  "[" @r5.font-lock-property-use-face
  (attribute name: (identifier) @r5.font-lock-property-use-face)
  "]" @r5.font-lock-property-use-face)

;; The keywords the mode lists, modifiers, and a name that is one of the
;; keywords.
[
  "using" "namespace" "class" "if" "else" "throw" "new" "for" "return"
  "await" "struct" "enum" "switch" "case" "default" "typeof" "try" "catch"
  "finally" "break" "foreach" "in" "yield" "get" "set" "when" "as" "out"
  "is" "while" "continue" "this" "ref" "goto" "interface" "from" "where"
  "select" "lock" "base" "record" "init" "with" "let" "static" "var" "do"
  "public" "private" "readonly" "unmanaged"
] @r6.font-lock-keyword-face
(modifier) @r6.font-lock-keyword-face
((identifier) @r6.font-lock-keyword-face
 (#any-of? @r6.font-lock-keyword-face
   "using" "namespace" "class" "if" "else" "throw" "new" "for" "return"
   "await" "struct" "enum" "switch" "case" "default" "typeof" "try" "catch"
   "finally" "break" "foreach" "in" "yield" "get" "set" "when" "as" "out"
   "is" "while" "continue" "this" "ref" "goto" "interface" "from" "where"
   "select" "lock" "base" "record" "init" "with" "let" "static" "var" "do"
   "public" "private" "readonly" "unmanaged"))

(comment) @r7.font-lock-comment-face

;; Names in expressions. A name counts as a variable in most places only
;; if it starts with a small letter and has a second character.
(conditional_expression (identifier) @r8.font-lock-variable-use-face.unfaced)
(postfix_unary_expression (identifier)* @r8.font-lock-variable-use-face.unfaced)
(initializer_expression
  (assignment_expression left: (identifier) @r8.font-lock-property-use-face.unfaced))
(anonymous_object_creation_expression
  (identifier) @r8.font-lock-property-use-face.unfaced
  (identifier) @r8.font-lock-variable-use-face.unfaced)
(anonymous_object_creation_expression
  (identifier) @r8.font-lock-property-use-face.unfaced
  [
    (object_creation_expression) (integer_literal) (string_literal)
    (binary_expression) (invocation_expression) (member_access_expression)
    (conditional_expression)
  ])
(interpolated_string_expression
  (interpolation (identifier) @r8.font-lock-variable-use-face.unfaced))
(interpolated_string_expression
  (interpolation
    (member_access_expression
      name: (identifier) @r8.font-lock-property-use-face.unfaced)))
((interpolated_string_expression
   (interpolation
     (member_access_expression
       expression: (identifier) @r8.font-lock-variable-use-face.unfaced)))
 (#match? @r8.font-lock-variable-use-face.unfaced "^[a-z][A-Za-z0-9]+"))
((element_access_expression (identifier) @r8.font-lock-variable-use-face.unfaced)
 (#match? @r8.font-lock-variable-use-face.unfaced "^[a-z][A-Za-z0-9]+"))
((return_statement (identifier) @r8.font-lock-variable-use-face.unfaced)
 (#match? @r8.font-lock-variable-use-face.unfaced "^[a-z][A-Za-z0-9]+"))
((return_statement
   (member_access_expression
     expression: (identifier) @r8.font-lock-variable-use-face.unfaced))
 (#match? @r8.font-lock-variable-use-face.unfaced "^[a-z][A-Za-z0-9]+"))
((is_pattern_expression
   expression: (identifier) @r8.font-lock-variable-use-face.unfaced)
 (#match? @r8.font-lock-variable-use-face.unfaced "^[a-z][A-Za-z0-9]+"))
((is_pattern_expression
   expression: (member_access_expression
                 expression: (identifier) @r8.font-lock-variable-use-face.unfaced))
 (#match? @r8.font-lock-variable-use-face.unfaced "^[a-z][A-Za-z0-9]+"))
(is_pattern_expression
  expression: (member_access_expression
                name: (identifier) @r8.font-lock-property-use-face.unfaced))
(is_pattern_expression
  pattern: (constant_pattern (identifier) @r8.font-lock-type-face.unfaced))
(is_pattern_expression
  pattern: (constant_pattern
             (member_access_expression name: (identifier) @r8.font-lock-type-face.unfaced)))
((binary_expression left: (identifier) @r8.font-lock-variable-use-face.unfaced)
 (#match? @r8.font-lock-variable-use-face.unfaced "^[a-z][A-Za-z0-9]+"))
((binary_expression right: (identifier) @r8.font-lock-variable-use-face.unfaced)
 (#match? @r8.font-lock-variable-use-face.unfaced "^[a-z][A-Za-z0-9]+"))
(assignment_expression right: (identifier) @r8.font-lock-variable-use-face.unfaced)
(expression_statement
  (assignment_expression left: (identifier) @r8.font-lock-variable-use-face.unfaced))
(if_statement condition: (identifier) @r8.font-lock-variable-use-face.unfaced)
;; A method called on something, before the plain member access.
(invocation_expression
  function: (member_access_expression
              name: (identifier) @r8.font-lock-function-call-face.unfaced))
(invocation_expression
  function: (member_access_expression
              name: (generic_name (identifier) @r8.font-lock-function-call-face.unfaced)))
(member_access_expression
  expression: (identifier) @r8.font-lock-variable-use-face.unfaced
  name: (identifier) @r8.font-lock-property-use-face.unfaced)

;; Strings: a whole one, or with an escape in it its quotes alone; the
;; text and the quotes of an interpolated one.
[
  (string_literal) (verbatim_string_literal) (string_content) "\""
  (interpolation_start) (interpolation_quote)
] @r9.font-lock-string-face.unfaced

;; Types. A nullable one is taken whole, its `?` too, or not at all.
[(predefined_type) (implicit_type)] @r10.font-lock-type-face.unfaced
(nullable_type) @r10.font-lock-type-face.unfaced
(type_parameter (identifier) @r10.font-lock-type-face.unfaced)
(type_argument_list (identifier) @r10.font-lock-type-face.unfaced)
(type_argument_list (generic_name (identifier) @r10.font-lock-type-face.unfaced))
(base_list (generic_name (identifier) @r10.font-lock-type-face.unfaced))
(array_type (identifier) @r10.font-lock-type-face.unfaced)
(qualified_name name: (generic_name (identifier) @r10.font-lock-type-face.unfaced))
(cast_expression (identifier) @r10.font-lock-type-face.unfaced)
(cast_expression (generic_name (identifier) @r10.font-lock-type-face.unfaced))
"operator" @r10.font-lock-type-face.unfaced
(type_parameter_constraints_clause (identifier) @r10.font-lock-type-face.unfaced)
(type_parameter_constraint (type type: (identifier) @r10.font-lock-type-face.unfaced))
(type_parameter_constraint
  (type type: (generic_name (identifier) @r10.font-lock-type-face.unfaced)))
(typeof_expression (identifier) @r10.font-lock-type-face.unfaced)
(object_creation_expression type: (identifier) @r10.font-lock-type-face.unfaced)
(object_creation_expression
  type: (generic_name (identifier) @r10.font-lock-type-face.unfaced))
(as_expression right: (identifier) @r10.font-lock-type-face.unfaced)
(as_expression right: (generic_name (identifier) @r10.font-lock-type-face.unfaced))

;; What declarations name, and the types in them.
(qualified_name (identifier) @r11.font-lock-type-face.unfaced)
(using_directive (identifier) @r11.font-lock-type-face.unfaced)
(enum_declaration (identifier) @r11.font-lock-type-face.unfaced)
(enum_member_declaration (identifier) @r11.font-lock-variable-name-face.unfaced)
(field_declaration
  (variable_declaration
    (variable_declarator name: (identifier) @r11.font-lock-variable-name-face.unfaced)))
(interface_declaration (identifier) @r11.font-lock-type-face.unfaced)
(struct_declaration (identifier) @r11.font-lock-type-face.unfaced)
(record_declaration (identifier) @r11.font-lock-type-face.unfaced)
(namespace_declaration (identifier) @r11.font-lock-type-face.unfaced)
(base_list (identifier) @r11.font-lock-type-face.unfaced)
(property_declaration
  type: (nullable_type) @r11.font-lock-type-face.unfaced
  name: (identifier) @r11.font-lock-variable-name-face.unfaced)
(property_declaration
  type: (predefined_type) @r11.font-lock-type-face.unfaced
  name: (identifier) @r11.font-lock-variable-name-face.unfaced)
(property_declaration
  type: (identifier) @r11.font-lock-type-face.unfaced
  name: (identifier) @r11.font-lock-variable-name-face.unfaced)
(class_declaration (identifier) @r11.font-lock-type-face.unfaced)
(constructor_declaration name: (_) @r11.font-lock-type-face.unfaced)
(method_declaration
  returns: [(identifier) (predefined_type)] @r11.font-lock-type-face.unfaced)
(method_declaration
  returns: (generic_name (identifier) @r11.font-lock-type-face.unfaced))
(method_declaration name: (_) @r11.font-lock-function-name-face.unfaced)
;; A variable has a face where it is given one of these for its value.
(variable_declarator
  name: (identifier) @r11.font-lock-variable-name-face.unfaced
  [
    (object_creation_expression) (integer_literal) (string_literal)
    (binary_expression) (invocation_expression) (await_expression)
    (member_access_expression) (conditional_expression)
  ])
(catch_declaration type: (identifier) @r11.font-lock-type-face.unfaced)
(catch_declaration name: (identifier) @r11.font-lock-variable-name-face.unfaced)
(variable_declaration (identifier) @r11.font-lock-type-face.unfaced)
(variable_declaration
  (qualified_name name: (generic_name (identifier) @r11.font-lock-type-face.unfaced)))
(variable_declaration (generic_name (identifier) @r11.font-lock-type-face.unfaced))
(parameter type: (identifier) @r11.font-lock-type-face.unfaced)
(parameter type: (generic_name (identifier) @r11.font-lock-type-face.unfaced))
(parameter name: (identifier) @r11.font-lock-variable-name-face.unfaced)
(lambda_expression (identifier) @r11.font-lock-variable-name-face.unfaced)
(lambda_expression
  parameters: (implicit_parameter) @r11.font-lock-variable-name-face.unfaced)
(declaration_expression type: (identifier) @r11.font-lock-type-face.unfaced)
(declaration_expression name: (identifier) @r11.font-lock-variable-name-face.unfaced)
