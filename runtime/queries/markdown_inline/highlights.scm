;; Highlight query for Markdown's inline content, noel's own, written
;; against tree-sitter-markdown-inline's node types to give the faces the
;; oracle Emacs's markdown-ts-mode shows. Its captures are ranked as
;; ../markdown/highlights.scm says, together with that query's.

;; Emphasis, bold and strikethrough, over their markup.
(emphasis) @r4.markdown-ts-emphasis
(strong_emphasis) @r4.markdown-ts-bold
(strikethrough) @r4.markdown-ts-strikethrough
(emphasis_delimiter) @r5.markdown-ts-delimiter

;; Code spans: the code and its backticks, the backticks marked first.
(code_span) @r2.markdown-ts-code-span
(code_span_delimiter) @r1.markdown-ts-delimiter

;; Links and images: the text, the destination and title, and the
;; brackets and parentheses around them as markup. A full reference
;; link's label is left alone.
(_ (link_text) @r4.markdown-ts-link)
(image (image_description) @r4.markdown-ts-link)
(_ [(link_destination) (link_title)] @r4.markdown-ts-link-destination)
(inline_link ["[" "]" "(" ")"] @r1.markdown-ts-delimiter)
(full_reference_link ["[" "]"] @r1.markdown-ts-delimiter)
(collapsed_reference_link ["[" "]"] @r1.markdown-ts-delimiter)
(shortcut_link ["[" "]"] @r1.markdown-ts-delimiter)
(image ["!" "[" "]" "(" ")"] @r1.markdown-ts-delimiter)
[(uri_autolink) (email_autolink)] @r4.markdown-ts-link

;; Escapes, line breaks, references to characters, HTML and LaTeX.
(backslash_escape) @r1.markdown-ts-delimiter.first
(hard_line_break "\\" @r4.markdown-ts-hard-line-break-backslash)
((hard_line_break) @r4.markdown-ts-hard-line-break-space.chomp
  (#match? @r4.markdown-ts-hard-line-break-space.chomp "^ "))
(entity_reference) @r4.markdown-ts-entity-reference
(numeric_character_reference) @r4.markdown-ts-numeric-character-reference
(html_tag) @r4.markdown-ts-html-tag
(latex_block) @r4.markdown-ts-latex
