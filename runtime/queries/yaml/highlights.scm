;; Highlight query for YAML, noel's own, written against tree-sitter-yaml's
;; node types to give the faces the oracle Emacs's yaml-ts-mode shows
;; (tests/highlight/emacs/deploy.yaml.json). Captures are ranked
;; (crates/noel-syntax/src/ranked.rs): a character shows the face of the
;; lowest rank over it.

(comment) @r1.font-lock-comment-face

;; Keys, whatever their scalar, then the scalars elsewhere.
(block_mapping_pair key: (_) @r2.font-lock-property-use-face)
(flow_pair key: (_) @r2.font-lock-property-use-face)
(escape_sequence) @r3.font-lock-escape-face
[(double_quote_scalar) (single_quote_scalar) (block_scalar)] @r4.font-lock-string-face
(string_scalar) @r4.font-lock-string-face
[(integer_scalar) (float_scalar)] @r4.font-lock-number-face
[(boolean_scalar) (null_scalar)] @r4.font-lock-constant-face

;; Anchors and aliases, by name.
[(anchor_name) (alias_name)] @r4.font-lock-type-face

;; Directives, and tags.
(yaml_directive) @r4.font-lock-constant-face
(tag) @r4.font-lock-type-face
