;;; author.el --- the author's major modes, for noel's recorders -*- lexical-binding: t -*-

;; Test tooling only; nothing here is part of noel. The recorders
;; (tests/oracle/harness.el, tests/oracle-tty/harness-tty.el,
;; tests/highlight/emacs-faces.el, tests/imenu/record.el and the structure
;; recorder) load this file to open each language in the mode the
;; author's Emacs uses (design §15), with that mode's settings from the
;; author's config:
;;
;; - The oracle Emacs's own modes, the tree-sitter ones among them, with
;;   the grammars `just _emacs-grammars' builds from the grammars noel
;;   uses, in $NOEL_EMACS_GRAMMARS.
;; - The author's hand-written modes in ~/.emacs.d/lisp, or the directory
;;   $NOEL_ORACLE_LISP names (the terminal oracle's $HOME is elsewhere),
;;   and the packages in ~/.emacs.d/elpa next to it.

;;; Code:

(require 'treesit)

(when-let* ((dir (getenv "NOEL_EMACS_GRAMMARS")))
  (setq treesit-extra-load-path (list dir)))

(defconst author--lisp
  (file-name-as-directory
   (or (getenv "NOEL_ORACLE_LISP") (expand-file-name "~/.emacs.d/lisp")))
  "The author's own modes.")

(add-to-list 'load-path author--lisp)
(add-to-list 'load-path (expand-file-name "rust-mode" author--lisp))
(dolist (dir (file-expand-wildcards
              (expand-file-name "../elpa/*/" author--lisp)))
  (add-to-list 'load-path dir t))

(defconst author--features '((go-dot-mod-mode . go-mode))
  "Modes defined in a file not named after them.")

(defun author-load-mode (mode)
  "Make MODE defined, loading its file if need be.
Some of the author's modes have no lexical-binding cookie, which the
oracle Emacs warns about in a *Warnings* buffer the recordings would
show, so that warning is inhibited while loading."
  (unless (fboundp mode)
    (let ((warning-inhibit-types '((files missing-lexbind-cookie))))
      (require (or (alist-get mode author--features)
                   (intern (replace-regexp-in-string "-mode\\'" ""
                                                     (symbol-name mode))))
               nil t)
      (unless (fboundp mode)
        (require mode)))))

(defun author-mode-hook (mode)
  "Do what the author's config does on turning on MODE, where it
affects editing."
  (pcase mode
    ('go-ts-mode
     (setq-local tab-width 4)
     (setq-local indent-tabs-mode t)
     (setq-local go-ts-mode-indent-offset 4))
    ('protobuf-ts-mode (setq-local protobuf-ts-indent-offset 2))))

(defun author-enable-mode (mode)
  "Turn on MODE in the current buffer as the author's Emacs does."
  (author-load-mode mode)
  (funcall mode)
  (author-mode-hook mode))

(defconst author-auto-mode-alist
  '(("WORKSPACE\\'" . bazel-mode)
    ("BUILD\\'" . bazel-mode)
    ("\\.bazel\\'" . bazel-mode)
    ("\\.bzl\\'" . bazel-mode)
    ("\\.tf\\(vars\\)?\\'" . terraform-mode)
    ;; The tree-sitter modes treesit-auto picks.
    ("\\.py\\'" . python-ts-mode)
    ("\\.[ch]\\'" . c-ts-mode)
    ("\\.proto\\'" . protobuf-ts-mode)
    ("/go\\.mod\\'" . go-mod-ts-mode)
    ("\\.\\(ba\\)?sh\\'" . bash-ts-mode)
    ("\\.toml\\'" . toml-ts-mode)
    ("\\.ya?ml\\'" . yaml-ts-mode)
    ("\\.js\\'" . js-ts-mode)
    ("\\.ts\\'" . typescript-ts-mode)
    ("\\.tsx\\'" . tsx-ts-mode)
    ("\\.go\\'" . go-ts-mode)
    ("\\.rs\\'" . rust-ts-mode)
    ("\\.json\\'" . json-ts-mode))
  "The file names the author's modes take, before Emacs's own.")

(defun author-set-mode-for-file ()
  "Turn on the author's mode for the visited file's name, if it has one."
  (let ((mode (assoc-default buffer-file-name author-auto-mode-alist
                             #'string-match-p)))
    (when mode
      (author-enable-mode mode))))

(defun author-settings ()
  "Set what the author's config sets that affects editing, over the
recorders' own settings, which model an older config. It's
minimal-emacs.d's init.el with the author's post-init.el."
  (setq-default fill-column 70)
  (setq sentence-end-double-space nil
        kill-do-not-save-duplicates t
        history-length 300
        undo-limit 2080000
        undo-strong-limit 3120000
        undo-outer-limit 312000000
        blink-matching-paren nil
        revert-without-query '(".")
        scroll-error-top-bottom t)
  ;; The display.
  (column-number-mode -1)
  (display-time-mode -1)
  (setq-default truncate-lines t
                word-wrap t)
  (setq truncate-partial-width-windows nil
        hscroll-margin 2
        hscroll-step 1
        scroll-conservatively 20
        scroll-step 0
        scroll-preserve-screen-position t
        next-screen-context-lines 0
        split-width-threshold 170
        split-height-threshold nil
        compilation-window-height nil)
  ;; The rest.
  (setq help-window-select t
        tab-always-indent 'complete
        uniquify-buffer-name-style 'forward
        comment-empty-lines t
        find-file-visit-truename t
        confirm-nonexistent-file-or-buffer nil
        compilation-scroll-output 'first-error
        ring-bell-function #'ignore
        vc-follow-symlinks t
        auto-save-default nil
        use-short-answers t))

(provide 'author)

;;; author.el ends here
