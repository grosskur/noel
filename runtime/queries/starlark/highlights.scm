;; Highlight queries for starlark, vendored by `just sync-queries`.
;; gmacs's edits are in highlights.patch next to this file.

;; From tree-sitter-starlark 1.3.0, queries/highlights.scm.

;; From tree-sitter-python licensed under MIT License
; Copyright (c) 2016 Max Brunsfeld

; Variables
(identifier) @variable

; gmacs: no guessing at types and constants from capitals, as in
; bazel-mode. Capture names are the ones gmacs's face table knows, rather
; than nvim's older ones (@conditional, @float, ...), and the captures
; that aren't faces (@spell, @conceal, @none) are gone.

((identifier) @constant.builtin
 (#match? @constant.builtin "^__[a-zA-Z0-9_]*__$"))

((identifier) @constant.builtin
 (#any-of? @constant.builtin
           ;; https://docs.python.org/3/library/constants.html
           "NotImplemented"
           "Ellipsis"
           "quit"
           "exit"
           "copyright"
           "credits"
           "license"))

(attribute
  attribute: (identifier) @variable.member)

; gmacs: Python's builtin types and exceptions are left alone, as in
; bazel-mode.

((assignment
  left: (identifier) @type.definition
  (type (identifier) @_annotation))
 (#eq? @_annotation "TypeAlias"))

((assignment
  left: (identifier) @type.definition
  right: (call
    function: (identifier) @_func))
 (#any-of? @_func "TypeVar" "NewType"))

;; Decorators
(decorator "@" @attribute)

(decorator
  (identifier) @attribute)
(decorator
  (attribute
    attribute: (identifier) @attribute))
(decorator
  (call (identifier) @attribute))
(decorator
  (call (attribute
          attribute: (identifier) @attribute)))

((decorator
  (identifier) @attribute.builtin)
 (#any-of? @attribute.builtin "classmethod" "property"))

;; Builtin functions: see the end.

;; Function definitions
(function_definition
  name: (identifier) @function)

(type (identifier) @type)
(type
  (subscript
    (identifier) @type)) ; type subscript: Tuple[int]

((call
  function: (identifier) @_isinstance
  arguments: (argument_list
    (_)
    (identifier) @type))
 (#eq? @_isinstance "isinstance"))

;; Parameters, and keyword arguments in calls: gmacs leaves them alone,
;; as bazel-mode does, so `name = ...` in rules doesn't stand out.
(parameters
  (identifier) @variable)
(keyword_argument
  name: (identifier) @variable)

;; Literals
(none) @constant.builtin
[(true) (false)] @boolean
((identifier) @variable.builtin
 (#eq? @variable.builtin "self"))
((identifier) @variable.builtin
 (#eq? @variable.builtin "cls"))

(integer) @number
(float) @number.float

(comment) @comment

(string) @string
[
  (escape_sequence)
  (escape_interpolation)
] @string.escape

; Tokens

[
  "-"
  "-="
  ":="
  "!="
  "*"
  "**"
  "**="
  "*="
  "/"
  "//"
  "//="
  "/="
  "&"
  "&="
  "%"
  "%="
  "^"
  "^="
  "+"
  "+="
  "<"
  "<<"
  "<<="
  "<="
  "<>"
  "="
  "=="
  ">"
  ">="
  ">>"
  ">>="
  "@"
  "@="
  "|"
  "|="
  "~"
  "->"
] @operator

; Keywords
[
  "and"
  "in"
  "not"
  "or"

  "del"
] @keyword.operator

[
  "def"
  "lambda"
] @keyword.function

[
  "async"
  "exec"
  "pass"
  "print"
  "with"
  "as"
] @keyword

[
  "return"
] @keyword.return

["if" "elif" "else" "match" "case"] @keyword.conditional

["for" "while" "break" "continue"] @keyword.repeat

["(" ")" "[" "]" "{" "}"] @punctuation.bracket

(interpolation
  "{" @punctuation.special
  "}" @punctuation.special)

["," "." ":" ";" (ellipsis)] @punctuation.delimiter

;; Error
(ERROR) @error

;; Starlark-specific

;; Assertion calls
(assert_keyword) @keyword

(assert_builtin) @function.builtin

;; Struct definitions
((call
  function: (identifier) @_func
  arguments: (argument_list
    (keyword_argument
	  name: (identifier) @variable.member)))
  (#eq? @_func "struct"))

;; Function calls

(call
  function: (identifier) @function.call)

(call
  function: (attribute
              attribute: (identifier) @function.method.call))

((call
   function: (identifier) @constructor)
 (#match? @constructor "^[A-Z]"))

((call
  function: (attribute
              attribute: (identifier) @constructor))
 (#match? @constructor "^[A-Z]"))

;; gmacs: `load` is a keyword, and the functions that BUILD files get as
;; builtins are builtins, as in bazel-mode.

((call
  function: (identifier) @keyword)
 (#eq? @keyword "load"))

((call
  function: (identifier) @function.builtin)
 (#any-of? @function.builtin
   "exports_files" "glob" "licenses" "package" "package_group" "select"
   "workspace"))
