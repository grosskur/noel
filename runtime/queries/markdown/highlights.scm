;; Highlight query for Markdown's block structure, noel's own, written
;; against tree-sitter-markdown's node types to give the faces the oracle
;; Emacs's markdown-ts-mode shows (tests/highlight/emacs/notes.md.json).
;; The text of each `inline' node is highlighted by
;; ../markdown_inline/highlights.scm.
;;
;; Each capture is RANK.FACE or RANK.FACE.RANGE (crates/noel-syntax/src/
;; ranked.rs). A character gets the faces of all the captures over it,
;; in the order of their RANK (r1 first), outer nodes before inner ones
;; of the same rank; the first is the one shown, the others lend it the
;; attributes it lacks. The ranks:
;;
;; - r1: markup that marks the start of a block or span: heading markers,
;;   quote markers, a code block's language.
;; - r2: code and table cells, and a code block's fences.
;; - r3: blocks that hold text: headings, quotes, tables.
;; - r4: spans in that text, and list items' markers.
;; - r5: the markup of a span.
;;
;; FACE is a markdown-ts face. RANGE narrows the node: `chomp' leaves
;; out a final newline, `inner' its first and last characters, `first'
;; keeps its first character, `skipblank' leaves out leading spaces and
;; tabs, and `closing' keeps just the closing sequence of `#'s of a
;; heading's text.

;; Headings: the whole line in the heading's face, its `#'s and a setext
;; heading's underline marked as markup.
(atx_heading (atx_h1_marker)) @r3.markdown-ts-heading-1.chomp
(atx_heading (atx_h2_marker)) @r3.markdown-ts-heading-2.chomp
(atx_heading (atx_h3_marker)) @r3.markdown-ts-heading-3.chomp
(atx_heading (atx_h4_marker)) @r3.markdown-ts-heading-4.chomp
(atx_heading (atx_h5_marker)) @r3.markdown-ts-heading-5.chomp
(atx_heading (atx_h6_marker)) @r3.markdown-ts-heading-6.chomp
[
  (atx_h1_marker)
  (atx_h2_marker)
  (atx_h3_marker)
  (atx_h4_marker)
  (atx_h5_marker)
  (atx_h6_marker)
] @r1.markdown-ts-delimiter
(atx_heading (inline) @r1.markdown-ts-delimiter.closing)

(setext_heading (paragraph) @r3.markdown-ts-setext-heading.chomp)
(setext_heading
  [(setext_h1_underline) (setext_h2_underline)]
    @r1.markdown-ts-delimiter @r3.markdown-ts-setext-heading)

;; Block quotes, whose `>' starts each line of a paragraph in them, but
;; not of the blocks nested in them.
(block_quote) @r3.markdown-ts-block-quote
(block_quote_marker) @r1.markdown-ts-delimiter
(block_quote (paragraph (inline (block_continuation) @r1.markdown-ts-delimiter)))

;; Lists.
[
  (list_marker_minus)
  (list_marker_plus)
  (list_marker_star)
  (list_marker_dot)
  (list_marker_parenthesis)
] @r4.markdown-ts-list-marker
(task_list_marker_unchecked) @r4.markdown-ts-task-unchecked
(task_list_marker_checked) @r4.markdown-ts-task-checked

;; Code blocks. A fenced block's text is left alone.
(fenced_code_block_delimiter) @r2.markdown-ts-delimiter
(info_string) @r2.markdown-ts-delimiter
(info_string (language) @r1.markdown-ts-language-keyword)
(indented_code_block) @r2.markdown-ts-indented-code-block

;; Tables: the header's cells and bars, the delimiter row, and each row's
;; cells, between bars of the delimiter row's face.
(pipe_table) @r3.markdown-ts-table
(pipe_table_header ["|" (pipe_table_cell)] @r2.markdown-ts-table-header)
(pipe_table_delimiter_row
  ["|" (pipe_table_delimiter_cell)] @r2.markdown-ts-table-delimiter-cell)
(pipe_table_row "|" @r2.markdown-ts-table-delimiter-cell)
(pipe_table_row (pipe_table_cell) @r2.markdown-ts-table-cell)

;; Other blocks.
(html_block) @r2.markdown-ts-html-block
(thematic_break) @r2.markdown-ts-thematic-break

;; Link reference definitions: the label without its brackets, then the
;; destination and title.
(link_reference_definition (link_label) @r4.markdown-ts-link.inner)
(link_reference_definition
  [(link_destination) (link_title)] @r4.markdown-ts-link-destination)
