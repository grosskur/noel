;; Elixir declarations are calls whose first argument names the definition.
(comment) @r1.font-lock-comment-face
((identifier) @r1.font-lock-comment-face
 (#match? @r1.font-lock-comment-face "^_"))
(alias) @r2.font-lock-type-face
[(atom) (quoted_atom) (keyword) (quoted_keyword) (boolean) (nil)] @r2.font-lock-constant-face
["after" "catch" "do" "else" "end" "fn" "rescue" "when"] @r1.font-lock-keyword-face
(call
  target: (identifier) @r2.font-lock-keyword-face
  (#any-of? @r2.font-lock-keyword-face
    "alias" "import" "require" "use" "def" "defp" "defmodule" "defmacro"
    "defmacrop" "defprotocol" "defimpl" "defstruct" "defdelegate" "defguard"
    "defguardp" "defexception" "if" "unless" "for" "cond" "case" "with"
    "receive" "try" "raise" "throw" "quote" "unquote" "unquote_splicing"))
(call
  target: (identifier) @_def
  (arguments
    . [
        (identifier) @r2.font-lock-function-name-face
        (call target: (identifier) @r2.font-lock-function-name-face)
        (binary_operator left: (call target: (identifier) @r2.font-lock-function-name-face))
      ])
  (#any-of? @_def "def" "defp" "defmacro" "defmacrop" "defdelegate" "defguard" "defguardp"))
(call
  target: (identifier) @_def
  (arguments
    . [
        (call (arguments (identifier) @r3.font-lock-variable-name-face))
        (binary_operator left: (call (arguments (identifier) @r3.font-lock-variable-name-face)))
      ])
  (#any-of? @_def "def" "defp" "defmacro" "defmacrop" "defdelegate" "defguard" "defguardp"))
(unary_operator
  operator: "@"
  operand: (call target: (identifier) @_doc)
  (#any-of? @_doc "moduledoc" "doc" "typedoc")) @r1.font-lock-doc-face
(unary_operator operator: "@" operand: (identifier)) @r2.font-lock-builtin-face
(unary_operator operator: "@" @r3.font-lock-builtin-face
  operand: (call target: (identifier) @r3.font-lock-builtin-face))
(binary_operator operator: _ @r3.font-lock-operator-face)
(interpolation ["#{" "}"] @r3.font-lock-escape-face)
(interpolation) @r4.nil
(escape_sequence) @r2.font-lock-escape-face
[(string) (charlist) (sigil)] @r5.font-lock-string-face
(sigil
  (sigil_name) @_name
  (quoted_content) @r4.nil
  (#eq? @_name "H"))
