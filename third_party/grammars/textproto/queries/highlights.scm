(string) @string

(field_name) @attribute

(comment) @comment

(number) @number
; For stuff like "inf" and "-inf".
(scalar_value (identifier)) @number
(scalar_value (signed_identifier)) @number

; noel: the brackets are plain tokens.
["{" "}" "[" "]" "<" ">"] @punctuation.bracket
