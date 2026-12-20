;; LaTeX documents, classes, and packages.
[(line_comment) (block_comment) (comment_environment)] @r1.font-lock-comment-face

;; Sectioning commands and titles.
(part command: _ @r1.font-lock-keyword-face text: (curly_group) @r2.markdown-ts-heading-1)
(chapter command: _ @r1.font-lock-keyword-face text: (curly_group) @r2.markdown-ts-heading-1)
(section command: _ @r1.font-lock-keyword-face text: (curly_group) @r2.markdown-ts-heading-2)
(subsection command: _ @r1.font-lock-keyword-face text: (curly_group) @r2.markdown-ts-heading-3)
(subsubsection command: _ @r1.font-lock-keyword-face text: (curly_group) @r2.markdown-ts-heading-4)
(paragraph command: _ @r1.font-lock-keyword-face text: (curly_group) @r2.markdown-ts-heading-5)
(subparagraph command: _ @r1.font-lock-keyword-face text: (curly_group) @r2.markdown-ts-heading-6)
(title_declaration command: _ @r1.font-lock-keyword-face text: (curly_group) @r2.markdown-ts-heading-1)
(author_declaration command: _ @r1.font-lock-keyword-face)
(caption command: _ @r1.font-lock-keyword-face)

;; Environments.
(begin
  command: _ @r1.font-lock-keyword-face
  name: (curly_group_text text: (text) @r1.font-lock-type-face))
(end
  command: _ @r1.font-lock-keyword-face
  name: (curly_group_text text: (text) @r1.font-lock-type-face))

;; Includes and preamble directives.
(class_include
  command: _ @r1.font-lock-preprocessor-face
  path: (curly_group_path (path) @r2.font-lock-string-face))
(package_include
  command: _ @r1.font-lock-preprocessor-face
  paths: (curly_group_path_list (path) @r2.font-lock-string-face))
(latex_include
  command: _ @r1.font-lock-preprocessor-face
  path: (curly_group_path (path) @r2.font-lock-string-face))
(graphics_include
  command: _ @r1.font-lock-preprocessor-face
  path: (curly_group_path (path) @r2.font-lock-string-face))
(bibtex_include
  command: _ @r1.font-lock-preprocessor-face
  paths: (curly_group_path_list (path) @r2.font-lock-string-face))
(bibstyle_include
  command: _ @r1.font-lock-preprocessor-face
  path: (curly_group_path (path) @r2.font-lock-string-face))
(verbatim_include
  command: _ @r1.font-lock-preprocessor-face
  path: (curly_group_path (path) @r2.font-lock-string-face))

;; Command, environment, and theorem definitions.
(new_command_definition
  command: _ @r1.font-lock-keyword-face
  declaration: (curly_group_command_name command: (command_name) @r1.font-lock-function-name-face))
(new_command_definition
  command: _ @r1.font-lock-keyword-face
  declaration: (command_name) @r1.font-lock-function-name-face)
(old_command_definition
  command: _ @r1.font-lock-keyword-face
  declaration: (command_name) @r1.font-lock-function-name-face)
(let_command_definition
  command: _ @r1.font-lock-keyword-face
  declaration: (command_name) @r1.font-lock-function-name-face)
(environment_definition
  command: _ @r1.font-lock-keyword-face
  name: (curly_group_text text: (text) @r1.font-lock-type-face))
(theorem_definition
  command: _ @r1.font-lock-keyword-face
  name: (curly_group_text_list (text) @r1.font-lock-type-face))

;; Labels, references, citations, and hyperlinks.
(label_definition
  command: _ @r1.font-lock-builtin-face
  name: (curly_group_label (label) @r2.font-lock-constant-face))
(label_reference
  command: _ @r1.font-lock-builtin-face
  names: (curly_group_label_list (label) @r2.font-lock-constant-face))
(label_reference_range
  command: _ @r1.font-lock-builtin-face
  from: (curly_group_label (label) @r2.font-lock-constant-face)
  to: (curly_group_label (label) @r2.font-lock-constant-face))
(citation
  command: _ @r1.font-lock-builtin-face
  keys: (curly_group_text_list (text) @r2.font-lock-constant-face))
(hyperlink
  command: _ @r1.font-lock-builtin-face
  uri: (curly_group_uri (uri) @r2.markdown-ts-link))

;; Text formatting commands.
((generic_command
   command: (command_name) @_cmd
   arg: (curly_group) @r3.markdown-ts-bold)
 (#any-of? @_cmd "\\textbf" "\\mathbf" "\\bm"))
((generic_command
   command: (command_name) @_cmd
   arg: (curly_group) @r3.markdown-ts-emphasis)
 (#any-of? @_cmd "\\emph" "\\textit" "\\textsl"))
((generic_command
   command: (command_name) @_cmd
   arg: (curly_group) @r3.font-lock-constant-face)
 (#any-of? @_cmd "\\texttt" "\\verb"))

;; Verbatim and code listings.
(verbatim_environment verbatim: (comment) @r2.font-lock-constant-face)
(listing_environment code: (source_code) @r2.font-lock-constant-face)
(minted_environment code: (source_code) @r2.font-lock-constant-face)

;; List items, options, parameters, and generic commands.
(enum_item command: _ @r2.font-lock-builtin-face)
(key_value_pair key: (text) @r3.font-lock-variable-name-face)
(placeholder) @r2.font-lock-variable-name-face
(command_name) @r3.font-lock-keyword-face

;; Math environments and formulas (lower rank so commands inside math keep their face).
[(inline_formula) (displayed_equation) (math_environment)] @r5.markdown-ts-latex
