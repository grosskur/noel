;; Highlight query for Markdown's block structure: noel's own, after the
;; font-lock rules of Emacs's markdown-ts-mode
;; (lisp/textmodes/markdown-ts-mode.el), in their order. The inline
;; content is highlighted by ../markdown_inline/highlights.scm.
;;
;; Each capture is STAGE.HOW.FACE, or STAGE.HOW.FACE.RANGE:
;; - STAGE (s01 to s11) orders the rules of both queries: one stage's
;;   faces are all applied before the next's, each stage's in the order of
;;   its nodes, outer before inner.
;; - HOW is how the face goes on, as treesit's :override has it: `put'
;;   replaces the faces there (t), `keep' goes only where there are none
;;   in the whole range (nil), `prepend' goes before them and `append'
;;   after them. The first face is the one shown.
;; - FACE is a markdown-ts face without its `markdown-ts-' prefix.
;; - RANGE narrows the node: `chomp' leaves out a final newline, `inner'
;;   its first and last characters, `first' keeps just its first
;;   character, and `skipblank' leaves out its leading spaces and tabs.

;; Headings.
(atx_heading (atx_h1_marker)) @s02.append.heading-1.chomp
(atx_heading (atx_h2_marker)) @s02.append.heading-2.chomp
(atx_heading (atx_h3_marker)) @s02.append.heading-3.chomp
(atx_heading (atx_h4_marker)) @s02.append.heading-4.chomp
(atx_heading (atx_h5_marker)) @s02.append.heading-5.chomp
(atx_heading (atx_h6_marker)) @s02.append.heading-6.chomp
(setext_heading (paragraph) @s02.append.setext-heading.chomp)
(setext_heading (setext_h1_underline) @s02.append.setext-heading)
(setext_heading (setext_h2_underline) @s02.append.setext-heading)

[
  (atx_h1_marker)
  (atx_h2_marker)
  (atx_h3_marker)
  (atx_h4_marker)
  (atx_h5_marker)
  (atx_h6_marker)
  (setext_h1_underline)
  (setext_h2_underline)
] @s03.prepend.delimiter

;; Paragraph-level elements.
(thematic_break) @s04.keep.thematic-break
(html_block) @s04.keep.html-block
(indented_code_block) @s04.keep.indented-code-block
(list_item
  [(list_marker_star) (list_marker_plus) (list_marker_minus)]
    @s04.keep.list-marker.skipblank)
(list_item
  [(list_marker_dot) (list_marker_parenthesis)] @s04.keep.list-marker)
(list_item (task_list_marker_unchecked) @s04.keep.task-unchecked)
(list_item (task_list_marker_checked) @s04.keep.task-checked)
(link_reference_definition (link_label) @s04.keep.link.inner)
(link_reference_definition (link_destination) @s04.keep.link-destination)
(link_reference_definition (link_title) @s04.keep.link-destination)

;; Tables.
(pipe_table_header "|" @s05.prepend.table-header)
(pipe_table_header (pipe_table_cell) @s05.prepend.table-header)
(pipe_table_row "|" @s05.prepend.table-delimiter-cell)
(pipe_table_row (pipe_table_cell) @s05.prepend.table-cell)
(pipe_table_delimiter_row "|" @s05.prepend.table-delimiter-cell)
(pipe_table) @s05.prepend.table
(pipe_table_delimiter_row
  (pipe_table_delimiter_cell) @s05.prepend.table-delimiter-cell)

;; Block quotes and code fences: a fence's info string is a delimiter but
;; for its language. markdown-ts-mode also fontifies the code of a fenced
;; block with a language natively, in that language's mode, which noel
;; doesn't.
(block_quote) @s06.prepend.block-quote
(block_quote_marker) @s06.prepend.delimiter
(fenced_code_block_delimiter) @s06.prepend.delimiter
(fenced_code_block
  (info_string (language) @s06.prepend.language-keyword)
    @s06.prepend.delimiter)
(block_quote
  (paragraph (inline (block_continuation) @s06.prepend.delimiter)))
