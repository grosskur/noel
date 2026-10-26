;;; subdirs.el --- loaded first by the gmacs terminal oracle  -*- lexical-binding: t -*-

;; The oracle-tty runner puts this directory first in EMACSLOADPATH.
;; Emacs's startup loads `subdirs.el' from every `load-path' directory
;; before it initializes the terminal, so this runs before Emacs loads any
;; other Lisp.  -Q and -l are too late for this setting.
;;
;; Without it, native compilation would compile each library Emacs loads
;; in background processes, writing to ~/.emacs.d/eln-cache (the case
;; directory, since the runner sets $HOME to it), and could pop up a
;; *Warnings* window at a random moment.

(setq native-comp-jit-compilation nil)

;;; subdirs.el ends here
