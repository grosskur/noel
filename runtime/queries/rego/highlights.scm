;; Rego (Open Policy Agent).
(comment) @r1.font-lock-comment-face
[
  (and)
  (as)
  (contains)
  (default)
  (else)
  (every)
  (if)
  (import)
  (in)
  (not)
  (or)
  (package)
  (some)
  (with)
] @r1.font-lock-keyword-face
[(boolean) "null"] @r2.font-lock-constant-face
(number) @r2.font-lock-number-face
[(string_escape) (interpolation_escape)] @r1.font-lock-escape-face
(rule_head (var) @r1.font-lock-function-name-face)
(expr_call func_name: (fn_name (var) @r2.font-lock-function-call-face))
(object_item key: (_) @r2.font-lock-property-name-face)
(interpolation) @r4.nil
[(string) (quoted_string) (raw_string) (interpolated_string_double) (interpolated_string_raw)] @r5.font-lock-string-face
