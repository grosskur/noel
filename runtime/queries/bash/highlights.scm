;; Highlight query for shell scripts, noel's own, written against
;; tree-sitter-bash's node types to give the faces the oracle Emacs's
;; bash-ts-mode shows. Captures are ranked (crates/noel-syntax/src/
;; ranked.rs): a character shows the face of the lowest rank over it.

(comment) @r1.font-lock-comment-face
[(heredoc_start) (heredoc_body)] @r1.sh-heredoc

;; Expansions, in strings too: `$` and `${ }` as brackets around the
;; variable. A special parameter, `$@`, is left to the string.
(simple_expansion "$" @r2.font-lock-bracket-face . (variable_name))
(simple_expansion (variable_name) @r2.font-lock-variable-use-face)
(expansion ["${" "}"] @r2.font-lock-bracket-face)
(expansion (variable_name) @r2.font-lock-variable-use-face)
(expansion (subscript name: (variable_name) @r2.font-lock-variable-name-face))
(command_substitution (command name: (command_name) @r2.sh-quoted-exec))

[(string) (raw_string) (ansi_c_string) (translated_string)] @r3.font-lock-string-face

;; Functions and variables where they are defined.
(function_definition name: (word) @r4.font-lock-function-name-face)
(variable_assignment name: (variable_name) @r4.font-lock-variable-name-face)
(declaration_command (variable_name) @r4.font-lock-variable-name-face)
(unset_command (variable_name) @r4.font-lock-variable-name-face)
(for_statement variable: (variable_name) @r4.font-lock-variable-name-face)
(arithmetic_expansion (binary_expression left: (variable_name) @r4.font-lock-variable-name-face))
(compound_statement (binary_expression left: (variable_name) @r4.font-lock-variable-name-face))
(case_item value: (word) @r4.font-lock-constant-face)

;; Commands, the ones that change the flow of control as keywords.
((command_name (word) @r5.font-lock-keyword-face)
 (#any-of? @r5.font-lock-keyword-face "break" "continue" "exec" "exit" "return" "trap"))
(command_name (word) @r5.font-lock-function-call-face)

[
  "case" "declare" "do" "done" "elif" "else" "esac" "export" "fi" "for"
  "function" "if" "in" "local" "readonly" "then" "unset" "while"
] @r5.font-lock-keyword-face
