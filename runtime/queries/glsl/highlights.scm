;; GLSL.
(comment) @r1.font-lock-comment-face
[
  "#define"
  "#elif"
  "#else"
  "#endif"
  "#if"
  "#ifdef"
  "#ifndef"
  "#include"
  (preproc_directive)
] @r1.font-lock-preprocessor-face
[
  "attribute"
  "break"
  "buffer"
  "case"
  "centroid"
  "coherent"
  "const"
  "continue"
  "default"
  "do"
  "else"
  "enum"
  "extern"
  "flat"
  "for"
  "highp"
  "if"
  "in"
  "inline"
  "inout"
  "invariant"
  "layout"
  "lowp"
  "mediump"
  "noperspective"
  "out"
  "patch"
  "precise"
  "precision"
  "readonly"
  "return"
  "sample"
  "shared"
  "sizeof"
  "smooth"
  "static"
  "struct"
  "subroutine"
  "switch"
  "typedef"
  "uniform"
  "union"
  "varying"
  "volatile"
  "while"
  "writeonly"
  (extension_storage_class)
] @r1.font-lock-keyword-face
[(true) (false) (null)] @r2.font-lock-constant-face
(number_literal) @r2.font-lock-number-face
[(string_literal) (system_lib_string) (char_literal)] @r2.font-lock-string-face
[(type_identifier) (primitive_type) (sized_type_specifier)] @r2.font-lock-type-face
(function_declarator declarator: (identifier) @r1.font-lock-function-name-face)
(preproc_def name: (identifier) @r1.font-lock-variable-name-face)
(preproc_function_def name: (identifier) @r1.font-lock-function-name-face)
(call_expression function: (identifier) @r2.font-lock-function-call-face)
(call_expression function: (field_expression field: (field_identifier) @r2.font-lock-function-call-face))
(field_identifier) @r2.font-lock-property-name-face
((identifier) @r2.font-lock-builtin-face
 (#match? @r2.font-lock-builtin-face "^gl_"))
