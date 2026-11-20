;;; harness-tty.el --- Emacs side of the noel terminal oracle  -*- lexical-binding: t -*-

;; The oracle-tty runner (crates/noel-oracle/src/tty.rs) starts
;;
;;   emacs -nw -Q -l harness-tty.el
;;
;; in a pseudo-terminal whose current directory and $HOME are the case's
;; temporary directory, so file prompts show "~/".  This file makes
;; `emacs -Q', whose defaults are noel's (design §2.3), deterministic,
;; visits the case's first file, and tells the runner each time Emacs is
;; idle, so it knows when redisplay has finished.
;;
;; Environment variables set by the runner:
;;   NOEL_ORACLE_FILE   the file to visit, relative to the case directory
;;                       (unset: stay in *scratch*)
;;   NOEL_ORACLE_POINT  1-based character position of point in that file
;;   NOEL_ORACLE_MARK   1-based character position of the (inactive) mark
;;   NOEL_ORACLE_MODE   the file's major mode (unset: text mode)
;;   NOEL_ORACLE_SETTINGS the case's settings, one "NAME VALUE" a line
;;   NOEL_ORACLE_LISP   the author's ~/.emacs.d/lisp, where modes Emacs
;;                       doesn't have load from
;;   NOEL_EMACS_GRAMMARS tree-sitter grammars for Emacs's own modes, such
;;                       as markdown-ts-mode's

;;; Keep the run self-contained and deterministic.

(load (expand-file-name "../author.el" (file-name-directory load-file-name)) nil t)

;; Nothing compiled into ~/.emacs.d/eln-cache, i.e. into the case
;; directory.
(setq native-comp-enable-subr-trampolines nil
      native-comp-jit-compilation nil)
;; If a case turns on display-time-mode: no "Mail" indicator, and the
;; load average even when it is below 0.1, so the mode line always has
;; the same fields.  The oracle masks the time and load.
(setq display-time-mail-file 'none
      display-time-load-average-threshold 0
      display-time-default-load-average 0)

;;; `emacs -Q', made deterministic for recording (design §2.3).

;; noel has no startup screen, no Lisp and so no lisp-interaction-mode
;; *scratch*, and no menu bar.
(setq inhibit-startup-screen t
      initial-scratch-message nil)
(menu-bar-mode -1)
(prefer-coding-system 'utf-8)
;; Every buffer is in text mode, unless the case names a mode.
(setq auto-mode-alist '(("" . text-mode))
      interpreter-mode-alist nil
      magic-mode-alist nil
      magic-fallback-mode-alist nil)
(setq initial-major-mode 'text-mode)
(with-current-buffer "*scratch*"
  (text-mode))
;; noel never writes backup or lock files (design §2.2).
(setq make-backup-files nil
      create-lockfiles nil)
(setq ;; As in tests/oracle/harness.el: as on a machine with 4 processors.
      compile-command (format "make -k -j%d " (ceiling 4 1.5)))
;; A steady cursor, no mouse, and the dark background noel's tests
;; assume.
(blink-cursor-mode 0)
(when (bound-and-true-p xterm-mouse-mode)
  (xterm-mouse-mode -1))
(setq frame-background-mode 'dark)
(mapc #'frame-set-background-mode (frame-list))

;; The case's own settings, as an init file would set them.
(dolist (line (split-string (or (getenv "NOEL_ORACLE_SETTINGS") "") "\n" t))
  (let ((sp (string-search " " line)))
    (author-set (substring line 0 sp) (string-trim (substring line sp)))))

;;; Visit the case's file.

(let ((file (getenv "NOEL_ORACLE_FILE"))
      (point (getenv "NOEL_ORACLE_POINT"))
      (mark (getenv "NOEL_ORACLE_MARK"))
      (mode (getenv "NOEL_ORACLE_MODE")))
  (when (and file (not (string-empty-p file)))
    (find-file file)
    (when (and mode (not (string-empty-p mode)))
      (author-enable-mode (intern mode)))
    (delete-other-windows)
    (when (and mark (not (string-empty-p mark)))
      (set-mark (string-to-number mark))
      (deactivate-mark))
    (goto-char (if (and point (not (string-empty-p point)))
                   (string-to-number point)
                 (point-min)))
    (let ((script (getenv "NOEL_ORACLE_SERVER"))
          (fake (getenv "NOEL_FAKE_LSP")))
      (when (and script (not (string-empty-p script))
                 fake (not (string-empty-p fake)))
        (require 'eglot)
        (setq eglot-server-programs `((,major-mode . (,fake ,script))))
        (let ((eglot-sync-connect t))
          (apply #'eglot (eglot--guess-contact)))
        (when-let* ((srv (eglot-current-server)))
          (dotimes (_ 3)
            (eglot--request srv :noel/barrier nil)
            (accept-process-output nil 0.05)))))))

;; Clear the startup echo-area message.
(message nil)

;;; Tell the runner whenever Emacs waits for input.

;; Idle timers run after redisplay has written its output, so when the
;; runner reads this private OSC sequence the screen is up to date.  The
;; terminal emulator in the runner ignores unknown OSC sequences.
(run-with-idle-timer
 0 t (lambda () (send-string-to-terminal "\e]5379;noel-oracle-idle\a")))

;;; harness-tty.el ends here
