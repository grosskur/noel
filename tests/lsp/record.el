;;; record.el --- record the client capabilities eglot announces  -*- lexical-binding: t -*-

;; Usage: /opt/bin/emacs -Q --batch -l tests/lsp/record.el OUT
;;
;; Writes to OUT, as JSON, the client capabilities the oracle Emacs's
;; eglot sends in `initialize' (`eglot-client-capabilities') for a
;; server on the local machine, as `emacs -Q' has them: with no
;; yasnippet and no Markdown renderer, for instance. The test
;; `client_capabilities_are_eglots' in crates/noel-core/tests/lsp.rs
;; compares noel's with them, but for those
;; tests/lsp/known-divergences.txt lists.

(require 'eglot)

(let ((out (pop command-line-args-left))
      (caps (cl-letf (((symbol-function 'eglot--trampish-p) #'ignore))
              (eglot-client-capabilities nil))))
  (with-temp-file out
    (insert (json-serialize caps :false-object :json-false :null-object nil))
    (json-pretty-print-buffer)
    (goto-char (point-max))
    (insert "\n")))
