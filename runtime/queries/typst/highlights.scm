;; Typst markup, code, and math.
(comment) @r1.font-lock-comment-face

;; Headings.
(heading "=" @r1.markdown-ts-delimiter) @r2.markdown-ts-heading-1
(heading "==" @r1.markdown-ts-delimiter) @r2.markdown-ts-heading-2
(heading "===" @r1.markdown-ts-delimiter) @r2.markdown-ts-heading-3
(heading "====" @r1.markdown-ts-delimiter) @r2.markdown-ts-heading-4
(heading "=====" @r1.markdown-ts-delimiter) @r2.markdown-ts-heading-5
(heading "======" @r1.markdown-ts-delimiter) @r2.markdown-ts-heading-6

;; Code keywords, literals, and definitions.
[
  "let"
  "set"
  "show"
  "import"
  "include"
  "as"
  "if"
  "else"
  "for"
  "in"
  "while"
  "return"
  "break"
  "continue"
  "context"
  "and"
  "or"
  "not"
] @r1.font-lock-keyword-face
[(bool) (none) (auto)] @r1.font-lock-constant-face
(escape) @r1.font-lock-escape-face
(unit) @r1.font-lock-type-face
(number) @r2.font-lock-number-face
(string) @r2.font-lock-string-face
(let pattern: (call item: (ident) @r1.font-lock-function-name-face))
(let pattern: (ident) @r1.font-lock-variable-name-face)
(call item: (ident) @r2.font-lock-function-call-face)
(call item: (field field: (ident) @r2.font-lock-function-call-face))
(tagged field: (ident) @r2.font-lock-property-name-face)
(code "#" @r2.font-lock-preprocessor-face)

;; Markup spans, references, raw blocks, and math.
(url) @r2.markdown-ts-link
[(label) (ref)] @r2.font-lock-constant-face
(raw_blck lang: (ident) @r1.markdown-ts-language-keyword)
[(raw_span) (raw_blck)] @r3.font-lock-constant-face
(item "-" @r2.markdown-ts-list-marker)
(term "/" @r2.markdown-ts-list-marker term: (_) @r2.markdown-ts-bold)
(strong) @r3.markdown-ts-bold
(emph) @r3.markdown-ts-emphasis
(math) @r4.markdown-ts-latex
