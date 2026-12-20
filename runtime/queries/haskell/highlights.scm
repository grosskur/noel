;; Haskell.
(haddock) @r1.font-lock-doc-face
(comment) @r2.font-lock-comment-face
(pragma) @r1.font-lock-preprocessor-face
[
  "anyclass"
  "as"
  "case"
  "cases"
  "class"
  "data"
  "default"
  "deriving"
  "do"
  "else"
  "family"
  "forall"
  "foreign"
  "hiding"
  "if"
  "import"
  "in"
  "infix"
  "infixl"
  "infixr"
  "instance"
  "let"
  "mdo"
  "module"
  "newtype"
  "of"
  "pattern"
  "qualified"
  "rec"
  "role"
  "stock"
  "then"
  "type"
  "via"
  "where"
] @r1.font-lock-keyword-face
[(integer) (float)] @r2.font-lock-number-face
[(string) (char)] @r2.font-lock-string-face
[(unit) (unboxed_unit)] @r2.font-lock-constant-face
(quasiquote
  quoter: (_) @r1.font-lock-preprocessor-face
  body: (quasiquote_body) @r3.font-lock-string-face)
(function name: (variable) @r1.font-lock-function-name-face)
(bind name: (variable) @r1.font-lock-function-name-face)
(signature name: (variable) @r1.font-lock-function-name-face)
(signature names: (binding_list (variable) @r1.font-lock-function-name-face))
(field_name (variable) @r2.font-lock-property-name-face)
(module_id) @r2.font-lock-type-face
(name) @r2.font-lock-type-face
(constructor) @r2.font-lock-constant-face
(type_param (variable) @r3.font-lock-type-face)
[(operator) (constructor_operator)] @r3.font-lock-operator-face
