;; PHP. An interpolated variable leaves the dollar sign unfontified.
[(php_tag) (php_end_tag)] @r1.font-lock-preprocessor-face
((comment) @r1.font-lock-doc-face
 (#match? @r1.font-lock-doc-face "^/\\*\\*"))
(comment) @r2.font-lock-comment-face
[
  "abstract" "and" "as" "break" "case" "catch" "class" "clone" "const"
  "continue" "declare" "default" "do" "echo" "else" "elseif" "enddeclare"
  "endfor" "endforeach" "endif" "endswitch" "endwhile" "enum" "exit"
  "extends" "final" "finally" "fn" "for" "foreach" "function" "global"
  "goto" "if" "implements" "include" "include_once" "instanceof" "insteadof"
  "interface" "list" "match" "namespace" "new" "or" "parent" "print"
  "private" "protected" "public" "readonly" "require" "require_once"
  "return" "self" "static" "switch" "throw" "trait" "try" "unset" "use"
  "while" "xor" "yield" "yield from"
] @r2.font-lock-keyword-face
(relative_scope) @r1.font-lock-builtin-face
((name) @r1.font-lock-builtin-face
 (#match? @r1.font-lock-builtin-face "^__(construct|destruct|get|set|call|callStatic|isset|unset|invoke|toString|sleep|wakeup|clone|serialize|unserialize|debugInfo|[A-Z]+__)$"))
(scoped_call_expression scope: (name) @r1.font-lock-constant-face)
(scoped_property_access_expression scope: (name) @r1.font-lock-constant-face)
(class_constant_access_expression (name) @r1.font-lock-constant-face)
[(boolean) (null)] @r2.font-lock-constant-face
[(integer) (float)] @r2.font-lock-number-face
[(primitive_type) (named_type) (namespace_name) (bottom_type)] @r2.font-lock-type-face
(class_declaration name: (name) @r2.font-lock-type-face)
(trait_declaration name: (name) @r2.font-lock-type-face)
(enum_declaration name: (name) @r2.font-lock-type-face)
(interface_declaration name: (name) @r2.font-lock-type-face)
(namespace_use_clause (name) @r2.font-lock-type-face)
(namespace_use_clause (qualified_name) @r2.font-lock-type-face)
(base_clause (name) @r2.font-lock-type-face)
(class_interface_clause (name) @r2.font-lock-type-face)
(object_creation_expression (name) @r2.font-lock-type-face)
(function_definition name: (name) @r2.font-lock-function-name-face)
(method_declaration name: (name) @r2.font-lock-function-name-face)
(const_element (name) @r2.font-lock-constant-face)
(enum_case name: (name) @r2.font-lock-constant-face)
(variable_name
  (name) @r1.font-lock-keyword-face
  (#eq? @r1.font-lock-keyword-face "this"))
(variable_name (name) @r2.font-lock-variable-name-face)
(member_access_expression name: (name) @r2.font-lock-variable-name-face)
(nullsafe_member_access_expression name: (name) @r2.font-lock-variable-name-face)
(variable_name) @r3.nil
(escape_sequence) @r2.font-lock-escape-face
[(string) (encapsed_string) (heredoc) (nowdoc)] @r4.font-lock-string-face
