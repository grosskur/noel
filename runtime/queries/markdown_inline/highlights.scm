;; Highlight query for Markdown's inline content, noel's own, written
;; against tree-sitter-markdown-inline's node types to give the faces the
;; oracle Emacs's markdown-ts-mode shows. Its captures are ranked as
;; ../markdown/highlights.scm says, together with that query's.

;; Emphasis, bold and strikethrough, over their markup.
(emphasis) @r4.emphasis
(strong_emphasis) @r4.bold
(strikethrough) @r4.strikethrough
(emphasis_delimiter) @r5.delimiter

;; Code spans: the code and its backticks, the backticks marked first.
(code_span) @r2.code-span
(code_span_delimiter) @r1.delimiter

;; Links and images: the text, the destination and title, and the
;; brackets and parentheses around them as markup. A full reference
;; link's label is left alone.
(_ (link_text) @r4.link)
(image (image_description) @r4.link)
(_ [(link_destination) (link_title)] @r4.link-destination)
(inline_link ["[" "]" "(" ")"] @r1.delimiter)
(full_reference_link ["[" "]"] @r1.delimiter)
(collapsed_reference_link ["[" "]"] @r1.delimiter)
(shortcut_link ["[" "]"] @r1.delimiter)
(image ["!" "[" "]" "(" ")"] @r1.delimiter)
[(uri_autolink) (email_autolink)] @r4.link

;; Escapes, line breaks, references to characters, HTML and LaTeX.
(backslash_escape) @r1.delimiter.first
(hard_line_break "\\" @r4.hard-line-break-backslash)
((hard_line_break) @r4.hard-line-break-space.chomp
  (#match? @r4.hard-line-break-space.chomp "^ "))
(entity_reference) @r4.entity-reference
(numeric_character_reference) @r4.numeric-character-reference
(html_tag) @r4.html-tag
(latex_block) @r4.latex
