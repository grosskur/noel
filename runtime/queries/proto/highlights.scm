;; Highlight query for Protocol Buffers, noel's own, written against
;; tree-sitter-proto's node types to give the faces the oracle Emacs's
;; protobuf-ts-mode shows (tests/highlight/emacs/inventory.proto.json).
;; Captures are ranked (crates/noel-syntax/src/ranked.rs): a character
;; shows the face of the lowest rank over it.

(comment) @r1.font-lock-comment-face
(string) @r2.font-lock-string-face

;; Messages, enums and services by name, the types of fields, and the
;; package; RPCs as functions.
[(message_name) (enum_name) (service_name)] @r3.font-lock-type-face
(rpc_name) @r3.font-lock-function-name-face
[(type) (key_type) (message_or_enum_type)] @r3.font-lock-type-face
(package (full_ident) @r3.font-lock-type-face)
["map" "oneof"] @r3.font-lock-type-face

;; Every other name.
(identifier) @r4.font-lock-variable-name-face

[
  "edition" "enum" "extend" "extensions" "import" "message" "option"
  "optional" "package" "public" "repeated" "required" "returns" "rpc"
  "service" "syntax" "weak"
] @r4.font-lock-keyword-face
