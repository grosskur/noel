;; Highlight query for Markdown's inline content, the text of each
;; `inline' node of ../markdown/highlights.scm's tree: noel's own, after
;; the font-lock rules of Emacs's markdown-ts-mode, with captures named as
;; that file explains.

;; Link and image brackets.
(inline_link ["[" "]" "(" ")"] @s01.put.delimiter)
(full_reference_link ["[" "]"] @s01.put.delimiter)
(collapsed_reference_link ["[" "]"] @s01.put.delimiter)
(shortcut_link ["[" "]"] @s01.put.delimiter)
(image ["!" "[" "]" "(" ")"] @s01.put.delimiter)

;; Code spans.
(code_span) @s09.prepend.code-span
(code_span_delimiter) @s09.prepend.delimiter

;; Emphasis, links and the rest.
(link_destination) @s10.append.link-destination
(emphasis) @s10.append.emphasis
(strong_emphasis) @s10.append.bold
(strikethrough) @s10.append.strikethrough
(inline_link (link_text) @s10.append.link)
(full_reference_link (link_text) @s10.append.link)
(collapsed_reference_link (link_text) @s10.append.link)
(shortcut_link (link_text) @s10.append.link)
(image (image_description) @s10.append.link)
(uri_autolink) @s10.append.link
(email_autolink) @s10.append.link
(inline_link (link_title) @s10.append.link-destination)
(backslash_escape) @s10.append.delimiter.first
(entity_reference) @s10.append.entity-reference
(numeric_character_reference) @s10.append.numeric-character-reference
(html_tag) @s10.append.html-tag
((hard_line_break) @s10.append.hard-line-break-backslash.chomp
  (#match? @s10.append.hard-line-break-backslash.chomp "^\\\\"))
((hard_line_break) @s10.append.hard-line-break-space.chomp
  (#not-match? @s10.append.hard-line-break-space.chomp "^\\\\"))
(latex_block) @s10.append.latex

(emphasis_delimiter) @s11.append.delimiter
