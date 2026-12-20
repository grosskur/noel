;; Clojure, ClojureScript, ClojureC, EDN and Babashka.
[(comment) (dis_expr)] @r1.font-lock-comment-face
(num_lit) @r2.font-lock-number-face
[(bool_lit) (nil_lit) (kwd_lit)] @r2.font-lock-constant-face
[(str_lit) (char_lit) (regex_lit)] @r3.font-lock-string-face
(meta_lit value: (_) @r2.font-lock-preprocessor-face)

;; Definition forms, defined names, and docstrings.
(list_lit
  .
  value: (sym_lit) @r1.font-lock-keyword-face
  .
  value: (sym_lit) @r1.font-lock-function-name-face
  (#any-of? @r1.font-lock-keyword-face
    "def" "defn" "defn-" "defmacro" "defmulti" "defmethod" "defonce"
    "definline" "defstruct" "deftest" "declare"))
(list_lit
  .
  value: (sym_lit) @r1.font-lock-keyword-face
  .
  value: (sym_lit) @r1.font-lock-type-face
  (#any-of? @r1.font-lock-keyword-face
    "ns" "defprotocol" "defrecord" "deftype" "definterface"))
(list_lit
  .
  value: (sym_lit) @_def
  .
  value: (sym_lit)
  .
  value: (str_lit) @r1.font-lock-doc-face
  (#any-of? @_def
    "ns" "def" "defn" "defn-" "defmacro" "defmulti" "defonce"
    "defprotocol" "definline"))

;; Special forms and core control macros.
(list_lit
  .
  value: (sym_lit) @r2.font-lock-keyword-face
  (#any-of? @r2.font-lock-keyword-face
    "ns" "in-ns" "require" "import" "use" "refer"
    "def" "defn" "defn-" "defmacro" "defmulti" "defmethod" "defonce"
    "defprotocol" "defrecord" "deftype" "definterface" "defstruct"
    "definline" "deftest" "declare"
    "fn" "let" "letfn" "binding" "with-open" "with-redefs"
    "if" "if-not" "if-let" "if-some" "when" "when-not" "when-let"
    "when-first" "when-some" "cond" "condp" "case"
    "do" "doseq" "dotimes" "for" "loop" "recur"
    "try" "catch" "finally" "throw"
    "and" "or" "not" "->" "->>" "as->" "some->" "some->>" "cond->" "cond->>"
    "reify" "proxy" "extend-type" "extend-protocol"
    "quote" "var" "set!" "new" "doto" "comment" "delay" "future" "lazy-seq"))
(list_lit
  .
  value: (sym_lit) @r3.font-lock-function-call-face)
