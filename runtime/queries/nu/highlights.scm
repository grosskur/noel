;; Nushell.
(comment) @r1.font-lock-comment-face
[
  "alias"
  "catch"
  "const"
  "def"
  "else"
  "error"
  "export"
  "export-env"
  "extern"
  "finally"
  "if"
  "let"
  "loop"
  "match"
  "module"
  "mut"
  "try"
  "type"
  "use"
  "while"
] @r1.font-lock-keyword-face
(ctrl_for "for" @r1.font-lock-keyword-face "in" @r1.font-lock-keyword-face)
(attribute "@" @r1.font-lock-preprocessor-face)
(attribute_identifier) @r1.font-lock-preprocessor-face
[(val_bool) (val_nothing)] @r2.font-lock-constant-face
[(val_number) (val_date) (val_duration) (val_filesize) (val_binary)] @r2.font-lock-number-face
[(escape_sequence) (inter_escape_sequence)] @r1.font-lock-escape-face
(decl_def unquoted_name: (_) @r1.font-lock-function-name-face)
(decl_def quoted_name: (_) @r1.font-lock-function-name-face)
(decl_extern unquoted_name: (_) @r1.font-lock-function-name-face)
(decl_extern quoted_name: (_) @r1.font-lock-function-name-face)
(decl_alias unquoted_name: (_) @r1.font-lock-function-name-face)
(decl_alias quoted_name: (_) @r1.font-lock-function-name-face)
(decl_module unquoted_name: (_) @r1.font-lock-type-face)
(decl_module quoted_name: (_) @r1.font-lock-type-face)
(decl_type name: (_) @r1.font-lock-type-face)
(command head: (_) @r2.font-lock-function-call-face)
(flat_type) @r2.font-lock-type-face
(val_variable) @r2.font-lock-variable-name-face
(parameter param_name: (_) @r2.font-lock-variable-name-face)
(record_entry key: (identifier) @r2.font-lock-property-name-face)
(expr_interpolated) @r4.nil
[(val_string) (val_interpolated)] @r5.font-lock-string-face
