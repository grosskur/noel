;; Highlight query for go.work files, noel's own, written against the
;; vendored gowork grammar's node types to give the faces the oracle
;; Emacs's go-work-ts-mode shows (tests/highlight/emacs/go.work.json).
;; Captures are ranked (crates/noel-syntax/src/ranked.rs).

(comment) @r1.font-lock-comment-face

[
  "go" "replace" "use"
] @r2.font-lock-keyword-face

[(version) (go_version)] @r2.font-lock-number-face
