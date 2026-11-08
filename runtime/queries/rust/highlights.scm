;; Highlight query for Rust, noel's own, written against tree-sitter-rust's
;; node types to give the faces the oracle Emacs's rust-ts-mode shows
;; (tests/highlight/emacs/ring.rs.json). Captures are ranked
;; (crates/noel-syntax/src/ranked.rs): a character shows the face of the
;; lowest rank over it.
;;
;; - r1: comments and attributes, over everything in them.
;; - r2: escapes in strings.
;; - r3: strings and characters.
;; - r4: the names that declarations and patterns introduce, and the
;;   standard library's macros.
;; - r5: everything else: keywords, types, paths, literals.

;; Comments, doc comments in the doc face (the first pattern for a node
;; wins within a rank).
(line_comment (doc_comment)) @r1.font-lock-doc-face
(block_comment (doc_comment)) @r1.font-lock-doc-face
(line_comment) @r1.font-lock-comment-face.chomp
(block_comment) @r1.font-lock-comment-face

[(attribute_item) (inner_attribute_item)] @r1.font-lock-preprocessor-face

;; Strings and characters.
(string_literal (escape_sequence) @r2.font-lock-escape-face)
[(string_literal) (raw_string_literal) (char_literal)] @r3.font-lock-string-face

;; Functions, fields and enum variants where they are declared.
(function_item name: (identifier) @r4.font-lock-function-name-face)
(function_signature_item name: (identifier) @r4.font-lock-function-name-face)
(field_declaration name: (field_identifier) @r4.font-lock-property-name-face)
(enum_variant name: (identifier) @r4.font-lock-type-face)

;; Names that start with a capital letter, as types, enum variants and
;; constants are written, even in patterns.
((identifier) @r4.font-lock-type-face (#match? @r4.font-lock-type-face "^[A-Z]"))

;; But not the name a path ends with where it is called or imported.
(call_expression function: (scoped_identifier name: (identifier) @r4.nil))
(use_declaration argument: (scoped_identifier name: (identifier) @r4.nil))
(use_as_clause path: (scoped_identifier name: (identifier) @r4.nil))

;; Variables where patterns bind them: in let, parameters, closures, for,
;; if let and match arms (their guards too), and the variable an
;; assignment changes.
(let_declaration pattern: (identifier) @r4.font-lock-variable-name-face)
(parameter pattern: (identifier) @r4.font-lock-variable-name-face)
(closure_parameters (identifier) @r4.font-lock-variable-name-face)
(closure_parameters (parameter pattern: (identifier) @r4.font-lock-variable-name-face))
(for_expression pattern: (identifier) @r4.font-lock-variable-name-face)
(let_condition pattern: (_ (identifier) @r4.font-lock-variable-name-face))
(match_pattern (identifier) @r4.font-lock-variable-name-face)
(match_pattern (_ (identifier) @r4.font-lock-variable-name-face))
(match_pattern condition: (_ (identifier) @r4.font-lock-variable-name-face))
(tuple_pattern (identifier) @r4.font-lock-variable-name-face)
(slice_pattern (identifier) @r4.font-lock-variable-name-face)
(tuple_struct_pattern (identifier) @r4.font-lock-variable-name-face)
(reference_pattern (identifier) @r4.font-lock-variable-name-face)
(mut_pattern (identifier) @r4.font-lock-variable-name-face)
(struct_pattern (field_pattern (shorthand_field_identifier) @r4.font-lock-variable-name-face))
(assignment_expression left: (_) @r4.font-lock-variable-name-face.identifiers)
(compound_assignment_expr left: (_) @r4.font-lock-variable-name-face.identifiers)

;; Macros: the standard library's by name, and a macro_rules! definition
;; with its metavariables.
((macro_invocation macro: (identifier) @r4.font-lock-builtin-face)
 (#any-of? @r4.font-lock-builtin-face
   "assert" "assert_eq" "assert_ne" "cfg" "column" "compile_error" "concat"
   "dbg" "debug_assert" "debug_assert_eq" "debug_assert_ne" "env" "eprint"
   "eprintln" "file" "format" "format_args" "include" "include_bytes"
   "include_str" "line" "matches" "module_path" "option_env" "panic" "print"
   "println" "stringify" "thread_local" "todo" "unimplemented" "unreachable"
   "vec" "write" "writeln"))
(macro_definition "macro_rules!" @r4.font-lock-constant-face)
(macro_definition name: (identifier) @r4.font-lock-preprocessor-face)
(token_binding_pattern name: (metavariable) @r4.font-lock-variable-name-face)
(fragment_specifier) @r4.font-lock-type-face

;; Types.
[(type_identifier) (primitive_type)] @r5.font-lock-type-face

;; Paths: their modules, and the names they end with.
(scoped_identifier path: (identifier) @r5.font-lock-constant-face)
(scoped_identifier name: (identifier) @r5.font-lock-constant-face)
(scoped_type_identifier path: (identifier) @r5.font-lock-constant-face)
(scoped_use_list path: (identifier) @r5.font-lock-constant-face)
(use_wildcard (identifier) @r5.font-lock-constant-face)
(mod_item name: (identifier) @r5.font-lock-constant-face)

;; Literals.
[(integer_literal) (float_literal)] @r5.font-lock-number-face
(boolean_literal) @r5.font-lock-constant-face

;; Keywords.
[
  "as" "async" "await" "break" "const" "continue" "dyn" "else" "enum"
  "extern" "fn" "for" "if" "impl" "in" "let" "loop" "match" "mod" "move"
  "pub" "ref" "return" "static" "struct" "trait" "type" "union" "unsafe"
  "use" "where" "while"
  (crate) (self) (super) (mutable_specifier)
] @r5.font-lock-keyword-face
