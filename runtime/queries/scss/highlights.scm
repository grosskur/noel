;; SCSS stylesheets (CSS + Sass module system, mixins, control flow, variables).
[(comment) (js_comment)] @r1.font-lock-comment-face.unfaced
(escape_sequence) @r1.font-lock-escape-face
(string_value) @r2.font-lock-string-face.unfaced

;; At-rules and SCSS directives.
[
  "@media"
  "@import"
  "@charset"
  "@namespace"
  "@keyframes"
  "@supports"
  "@container"
  "@scope"
  "@use"
  "@forward"
  "@mixin"
  "@include"
  "@function"
  "@return"
  "@extend"
  "@at-root"
  "@debug"
  "@warn"
  "@error"
  "@if"
  "@else"
  "@elseif"
  "@each"
  "@for"
  "@while"
] @r3.font-lock-builtin-face.unfaced
(at_keyword) @r3.font-lock-builtin-face.unfaced
[
  "and"
  "or"
  "not"
  "only"
  "as"
  "with"
  "show"
  "hide"
  "from"
  "through"
  "to"
  "in"
  "if"
] @r3.font-lock-keyword-face.unfaced
[(to) (from)] @r3.font-lock-keyword-face.unfaced

;; Interpolation delimiters, variables, mixin/function definitions and calls.
(interpolation ["#{" "}"] @r3.font-lock-escape-face)
(mixin_statement name: (identifier) @r3.font-lock-function-name-face.unfaced)
(function_statement name: (identifier) @r3.font-lock-function-name-face.unfaced)
(include_statement (identifier) @r3.font-lock-function-call-face.unfaced)
(variable) @r4.font-lock-variable-name-face.unfaced
((property_name) @r4.font-lock-variable-name-face.unfaced
 (#match? @r4.font-lock-variable-name-face.unfaced "^(\\$|--)"))
((plain_value) @r4.font-lock-variable-name-face.unfaced
 (#match? @r4.font-lock-variable-name-face.unfaced "^--"))

;; Operators.
["=" "~=" "^=" "|=" "*=" "$=" "==" "!=" "<=" ">="] @r5.font-lock-operator-face.unfaced

;; Selectors.
(class_selector) @r6.css-selector.unfaced
(child_selector) @r6.css-selector.unfaced
(id_selector) @r6.css-selector.unfaced
(placeholder) @r6.css-selector.unfaced
(tag_name) @r6.css-selector.unfaced
(class_name) @r6.css-selector.unfaced
(nesting_selector) @r6.css-selector.unfaced
(universal_selector) @r6.css-selector.unfaced
(keyframe_block (integer_value) @r6.css-selector.unfaced)

;; Properties, function names, and plain values.
(property_name) @r7.css-property.unfaced
(function_name) @r8.font-lock-function-name-face.unfaced
(plain_value) @r8.font-lock-variable-name-face.unfaced

;; Numbers, units, flags, and !important.
[(integer_value) (float_value)] @r9.font-lock-number-face.unfaced
(unit) @r10.font-lock-constant-face.unfaced
[(important) (flag)] @r10.font-lock-builtin-face.unfaced

;; Query names and keyframe names.
[(keyword_query) (feature_name) (keyframes_name) (container_name)] @r11.font-lock-property-use-face.unfaced

;; Brackets and parse errors.
["(" ")" "[" "]" "{" "}"] @r12.font-lock-bracket-face.unfaced
(ERROR) @r13.error.unfaced
