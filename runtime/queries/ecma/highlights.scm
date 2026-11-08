;; Highlight query for what JavaScript, TypeScript and TSX share, noel's
;; own, written against their grammars' node types to give the faces the
;; oracle Emacs's js-ts-mode and typescript-ts-mode show (tests/highlight/
;; emacs/queue.ts.json): comments, strings, literals and keywords.
;; javascript/highlights.scm and typescript/highlights.scm (and
;; tsx/highlights.scm after it) add each language's names. Captures are ranked (crates/noel-syntax/src/ranked.rs): a
;; character shows the face of the lowest rank over it.
;;
;; - r1: doc comments (JavaScript's); r2: other comments.
;; - r2: what interpolations in template strings are made of.
;; - r3: strings and regexps.
;; - r4: names where they are declared.
;; - r5: names where they are used.
;; - r6: everything else: keywords, types, literals.

(comment) @r2.font-lock-comment-face

;; Template strings: their text, and the `${` and `}` around the code in
;; them, which is highlighted as code.
(template_substitution ["${" "}"] @r2.font-lock-misc-punctuation-face)
(template_string ["`" (string_fragment)] @r3.font-lock-string-face)
(escape_sequence) @r2.font-lock-escape-face
(string) @r3.font-lock-string-face
(regex) @r3.font-lock-regexp-face

;; Literals.
(number) @r6.font-lock-number-face
[(true) (false) (null) (undefined)] @r6.font-lock-constant-face
[(this) (super)] @r6.font-lock-keyword-face

;; Keywords, and the operators written as words.
[
  "as" "async" "await" "break" "case" "catch" "class" "const" "continue"
  "debugger" "default" "delete" "do" "else" "export" "extends" "finally"
  "for" "from" "function" "get" "if" "import" "in" "instanceof" "let"
  "new" "of" "return" "set" "static" "switch" "throw" "try" "typeof" "var"
  "void" "while" "with" "yield"
] @r6.font-lock-keyword-face
