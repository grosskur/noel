;; Captures for a made-up language, in every form a query has.
;; inherits: base

(comment) @comment
(string (escape_sequence) @string.escape) @string

; A field, a negated one, a wildcard and an anchor.
(function_definition
  name: (identifier) @function
  !type_parameters
  body: (block . (_) @first))

(call
  function: [
    (identifier) @function.call
    (attribute attribute: (identifier) @function.method)
  ]
  arguments: (argument_list (_)* @argument))

((identifier) @constant
  (#match? @constant "^[A-Z][A-Z_0-9]*$")
  (#set! priority 105))

((pair key: (_) @key value: "\"quoted\\n\"")+
  (#any-of? @key "name" "version"))

(expression/binary_expression operator: ["+" "-" "*" "/"] @operator)
(MISSING identifier) @error
(MISSING ";")
(ERROR) @error
_ @anything
