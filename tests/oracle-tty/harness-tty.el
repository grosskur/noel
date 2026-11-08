;;; harness-tty.el --- Emacs side of the noel terminal oracle  -*- lexical-binding: t -*-

;; The oracle-tty runner (crates/noel-oracle/src/tty.rs) starts
;;
;;   emacs -nw -Q -l harness-tty.el
;;
;; in a pseudo-terminal whose current directory and $HOME are the case's
;; temporary directory, so file prompts show "~/".  This file applies the
;; author's init.el settings that noel takes as its defaults (design
;; §2.3), visits the case's first file, and tells the runner each time
;; Emacs is idle, so it knows when redisplay has finished.
;;
;; Environment variables set by the runner:
;;   NOEL_ORACLE_FILE   the file to visit, relative to the case directory
;;                       (unset: stay in *scratch*)
;;   NOEL_ORACLE_POINT  1-based character position of point in that file
;;   NOEL_ORACLE_MARK   1-based character position of the (inactive) mark
;;   NOEL_ORACLE_MODE   the file's major mode (unset: text mode)
;;   NOEL_ORACLE_LISP   the author's ~/.emacs.d/lisp, where modes Emacs
;;                       doesn't have load from
;;   NOEL_EMACS_GRAMMARS tree-sitter grammars for Emacs's own modes, such
;;                       as markdown-ts-mode's

;;; Keep the run self-contained and deterministic.

(when-let* ((dir (getenv "NOEL_EMACS_GRAMMARS")))
  (setq treesit-extra-load-path (list dir)))

;; Redefining `yes-or-no-p' below would otherwise compile a native-code
;; trampoline into ~/.emacs.d/eln-cache, i.e. into the case directory.
(setq native-comp-enable-subr-trampolines nil
      native-comp-jit-compilation nil)
;; No "Mail" indicator in the mode line.
(setq display-time-mail-file 'none)
;; Show the load average even when it is below 0.1, so the mode line
;; always has the same fields.  The oracle masks the time and load.
(setq display-time-load-average-threshold 0)

;;; The author's settings (design §2.3).

(setq inhibit-startup-screen t
      initial-scratch-message nil)
(menu-bar-mode -1)
(prefer-coding-system 'utf-8)
(setq auto-mode-alist '(("" . text-mode))
      interpreter-mode-alist nil
      magic-mode-alist nil
      magic-fallback-mode-alist nil)
(setq-default major-mode 'text-mode)
(setq initial-major-mode 'text-mode)
(with-current-buffer "*scratch*"
  (text-mode))
(setq display-time-default-load-average 0)
(display-time-mode 1)
(column-number-mode 1)
(line-number-mode 1)
(setq scroll-conservatively 9999
      scroll-step 1
      scroll-preserve-screen-position t)
(setq-default indent-tabs-mode nil
              tab-width 4
              fill-column 76)
(setq make-backup-files nil
      create-lockfiles nil
      auto-save-default nil)
(fset 'yes-or-no-p 'y-or-n-p)
(defalias 'qrr 'query-replace-regexp)
(setq compilation-ask-about-save nil
      compilation-read-command nil
      compilation-window-height 15
      ;; As in tests/oracle/harness.el: as on a machine with 4 processors.
      compile-command (format "make -k -j%d " (ceiling 4 1.5)))
;; Without trampolines, natively compiled callers of `yes-or-no-p' would
;; miss the `fset' above; this makes them ask y/n as well.
(setq use-short-answers t)
(blink-cursor-mode 0)
(transient-mark-mode 1)
(setq require-final-newline nil
      mode-require-final-newline nil
      next-line-add-newlines nil)
(when (bound-and-true-p xterm-mouse-mode)
  (xterm-mouse-mode -1))
(setq frame-background-mode 'dark)
(mapc #'frame-set-background-mode (frame-list))

;;; Visit the case's file.

(defun harness--author-mode-hook (mode)
  "Do what the author's init.el hooks do in MODE, where it affects editing."
  (pcase mode
    ('typescript-mode (setq typescript-indent-level 2))
    ('yaml-mode (define-key yaml-mode-map "\C-m" #'newline-and-indent))
    ('protobuf-mode
     (c-add-style "my-style" '((c-basic-offset . 2) (indent-tabs-mode . nil)) t))
    ('json-mode
     (setq-local js-indent-level 2)
     (setq tab-width 2))))

(let ((file (getenv "NOEL_ORACLE_FILE"))
      (point (getenv "NOEL_ORACLE_POINT"))
      (mark (getenv "NOEL_ORACLE_MARK"))
      (mode (getenv "NOEL_ORACLE_MODE")))
  (when (and file (not (string-empty-p file)))
    (find-file file)
    (when (and mode (not (string-empty-p mode)))
      (let ((m (intern mode)))
        (unless (fboundp m)
          (let ((lisp (getenv "NOEL_ORACLE_LISP")))
            (when lisp
              (add-to-list 'load-path lisp)
              (add-to-list 'load-path (expand-file-name "rust-mode" lisp))))
          ;; As in tests/oracle/harness.el: no *Warnings* window for the
          ;; author's modes without a lexical-binding cookie.
          (let ((warning-inhibit-types '((files missing-lexbind-cookie))))
            (require (or (alist-get m '((go-dot-mod-mode . go-mode)))
                         (intern (replace-regexp-in-string "-mode\\'" "" mode)))
                     nil t)
            (unless (fboundp m) (require m))))
        (funcall m)
        (harness--author-mode-hook m)))
    (delete-other-windows)
    (when (and mark (not (string-empty-p mark)))
      (set-mark (string-to-number mark))
      (deactivate-mark))
    (goto-char (if (and point (not (string-empty-p point)))
                   (string-to-number point)
                 (point-min)))))

;; Clear the startup echo-area message.
(message nil)

;;; Tell the runner whenever Emacs waits for input.

;; Idle timers run after redisplay has written its output, so when the
;; runner reads this private OSC sequence the screen is up to date.  The
;; terminal emulator in the runner ignores unknown OSC sequences.
(run-with-idle-timer
 0 t (lambda () (send-string-to-terminal "\e]5379;noel-oracle-idle\a")))

;;; harness-tty.el ends here
