;; Highlight query for go.mod files, noel's own, written against the
;; vendored gomod grammar's node types to give the faces the oracle
;; Emacs's go-mod-ts-mode shows (tests/highlight/emacs/go.mod.json).
;; Captures are ranked (crates/noel-syntax/src/ranked.rs).

(comment) @r1.font-lock-comment-face

[
  "exclude" "go" "ignore" "module" "replace" "require" "retract"
] @r2.font-lock-keyword-face

[(version) (go_version)] @r2.font-lock-number-face
