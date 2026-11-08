;; Highlight query for JSON, noel's own, written against tree-sitter-json's
;; node types to give the faces the oracle Emacs's json-ts-mode shows
;; (tests/highlight/emacs/fixture.json.json). Captures are ranked
;; (crates/noel-syntax/src/ranked.rs): a character shows the face of the
;; lowest rank over it, so a key's face hides the escapes in it, and an
;; escape's the string around it.

(pair key: (_) @r1.font-lock-property-use-face)
(escape_sequence) @r2.font-lock-escape-face
(string) @r3.font-lock-string-face

(number) @r1.font-lock-number-face
[(true) (false) (null)] @r1.font-lock-constant-face
(comment) @r1.font-lock-comment-face

["{" "}" "[" "]"] @r1.font-lock-bracket-face
[":" ","] @r1.font-lock-delimiter-face
