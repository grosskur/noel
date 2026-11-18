;; Highlight query for CMake, noel's own, written against
;; tree-sitter-cmake's node types to give the faces the oracle Emacs's
;; cmake-ts-mode shows (tests/highlight/emacs/CMakeLists.txt.json).
;; Captures are ranked (crates/noel-syntax/src/ranked.rs): a character
;; shows the face of the lowest rank over it.
;;
;; - r1: comments.
;; - r2: the names of variables referred to, in strings too.
;; - r3: escapes, and a `;` that separates a list's items.
;; - r4: strings: quoted and bracket arguments.
;; - r5: everything else: commands, keywords, numbers, constants.

[(line_comment) (bracket_comment)] @r1.font-lock-comment-face

;; `${name}`, `$ENV{name}` and `$CACHE{name}`: the name, with the
;; references inside it.
(variable) @r2.font-lock-variable-use-face

(escape_sequence) @r3.font-lock-escape-face
[(quoted_argument) (bracket_argument)] @r4.font-lock-string-face

;; A command's name, where it is called.
(normal_command (identifier) @r5.font-lock-function-call-face)

;; The commands that open and close a block, however they are cased.
;; cmake-ts-mode has no face for `block` and `endblock`.
[
  (if) (elseif) (else) (endif)
  (foreach) (endforeach)
  (while) (endwhile)
  (function) (endfunction)
  (macro) (endmacro)
] @r5.font-lock-keyword-face

;; An argument that is a number, with up to two points in it, or one of
;; the constants a condition takes for true or false.
((unquoted_argument) @r5.font-lock-number-face
 (#match? @r5.font-lock-number-face "^-?[0-9]*\\.?[0-9]*\\.?[0-9]+$"))
((unquoted_argument) @r5.font-lock-constant-face
 (#any-of? @r5.font-lock-constant-face
   "ON" "OFF" "TRUE" "FALSE" "YES" "NO" "Y" "N" "IGNORE" "NOTFOUND"))
