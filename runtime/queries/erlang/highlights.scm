;; Erlang.
((comment) @r1.font-lock-doc-face
 (#match? @r1.font-lock-doc-face "^%%"))
(comment) @r2.font-lock-comment-face
[
  "after"
  "and"
  "andalso"
  "band"
  "begin"
  "behavior"
  "behaviour"
  "bnot"
  "bor"
  "bsl"
  "bsr"
  "bxor"
  "callback"
  "case"
  "catch"
  "compile"
  "define"
  "div"
  "elif"
  "else"
  "end"
  "endif"
  "export"
  "export_type"
  "file"
  "fun"
  "if"
  "ifdef"
  "ifndef"
  "import"
  "include"
  "include_lib"
  "module"
  "nominal"
  "not"
  "of"
  "opaque"
  "optional_callbacks"
  "or"
  "orelse"
  "receive"
  "record"
  "rem"
  "spec"
  "try"
  "type"
  "undef"
  "when"
  "xor"
] @r1.font-lock-keyword-face
[(integer) (float)] @r2.font-lock-number-face
(char) @r2.font-lock-constant-face
(string) @r2.font-lock-string-face
(function_clause name: (atom) @r1.font-lock-function-name-face)
(spec fun: (atom) @r1.font-lock-function-name-face)
(callback fun: (atom) @r1.font-lock-function-name-face)
(fa fun: (atom) @r2.font-lock-function-name-face)
(call expr: (atom) @r2.font-lock-function-call-face)
(remote fun: (atom) @r2.font-lock-function-call-face)
(internal_fun fun: (atom) @r2.font-lock-function-call-face)
(module_attribute name: (atom) @r1.font-lock-type-face)
(behaviour_attribute name: (atom) @r2.font-lock-type-face)
(import_attribute module: (atom) @r2.font-lock-type-face)
(remote_module module: (atom) @r2.font-lock-type-face)
(record_decl name: (atom) @r1.font-lock-type-face)
(record_name name: (atom) @r2.font-lock-type-face)
(record_field name: (atom) @r2.font-lock-property-name-face)
(record_field_name name: (atom) @r2.font-lock-property-name-face)
(type_alias name: (type_name name: (atom) @r1.font-lock-type-face))
(opaque name: (type_name name: (atom) @r1.font-lock-type-face))
(nominal name: (type_name name: (atom) @r1.font-lock-type-face))
(pp_define lhs: (macro_lhs name: (_) @r1.font-lock-preprocessor-face))
(macro_call_expr name: (_) @r1.font-lock-preprocessor-face)
(wild_attribute name: (attr_name name: (atom) @r1.font-lock-preprocessor-face))
((var) @r2.font-lock-comment-face
 (#match? @r2.font-lock-comment-face "^_"))
(var) @r3.font-lock-variable-name-face
(atom) @r4.font-lock-constant-face
