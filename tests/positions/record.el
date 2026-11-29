;;; record.el --- record keys from every position of a file -*- lexical-binding: t -*-

;; Usage: /opt/bin/emacs -Q --batch -l tests/positions/record.el FILE MODE OUT
;;
;; Test tooling only; nothing here is part of noel.  Opens FILE in MODE,
;; one of the author's modes or of Emacs's tree-sitter modes with
;; grammars from the directory in $NOEL_EMACS_GRAMMARS, and from every
;; position in the buffer types each of the keys below, as a user would:
;; the command is the one the key is bound to in the mode, with its
;; prefix argument.  OUT gets the mode's name on its first line, then one
;; line per key: the key, a tab, and the result from each position
;; 1..point-max separated by spaces.  A result is the position point is
;; left at, `POINT,MARK' for a key that marks, or `eN@POINT' for the Nth
;; error and where point was when it was signaled; the error's echo-area
;; text is on a line `eN', a tab, and the message.  Positions are
;; Emacs's: 1-based character numbers.
;; crates/noel-core/tests/positions.rs types the same keys at noel and
;; compares.  `just position-dumps' runs this for every sample in
;; tests/positions/samples.txt.

;;; Code:

(require 'cl-lib)

;; The author's modes, and the grammars for Emacs's tree-sitter ones.
(load (expand-file-name "../author.el" (file-name-directory load-file-name)) nil t)

(defconst record--keys
  '(("M-e" "M-e" nil)
    ("M-a" "M-a" nil)
    ("M-2 M-e" "M-e" 2)
    ("M-2 M-a" "M-a" 2)
    ("M-}" "M-}" nil)
    ("M-{" "M-{" nil)
    ("M-2 M-}" "M-}" 2)
    ("M-2 M-{" "M-{" 2)
    ("M-h" "M-h" nil mark)
    ("C-M-u" "C-M-u" nil)
    ("M-2 C-M-u" "C-M-u" 2)
    ("C-u C-M-u" "C-M-u" (4))
    ("M-- C-M-u" "C-M-u" -))
  "Each key as noel's tests type it, the key itself, its prefix argument,
and `mark' when the result is point and the mark.")

(defun record--key (key arg)
  "Run the command KEY is bound to, interactively, with prefix ARG."
  (let* ((cmd (key-binding (kbd key)))
         (current-prefix-arg arg)
         (this-command cmd)
         (last-command nil))
    (call-interactively cmd)))

(let* ((file (pop command-line-args-left))
       (mode (intern (pop command-line-args-left)))
       (out (pop command-line-args-left))
       (errors nil)
       (lines nil))
  (with-temp-buffer
    (insert-file-contents file)
    (author-enable-mode mode)
    (transient-mark-mode 1)
    (font-lock-ensure)
    (syntax-propertize (point-max))
    (dolist (k record--keys)
      (let ((results nil))
        (dotimes (i (point-max))
          (goto-char (1+ i))
          (set-marker (mark-marker) nil)
          (setq mark-active nil)
          (push
           (save-excursion
             (condition-case err
                 (progn
                   (record--key (nth 1 k) (nth 2 k))
                   (if (nth 3 k)
                       (format "%d,%d" (point) (mark t))
                     (format "%d" (point))))
               (error
                (let* ((msg (error-message-string err))
                       (n (or (cl-position msg errors :test #'equal)
                              (progn (setq errors (append errors (list msg)))
                                     (1- (length errors))))))
                  (format "e%d@%d" n (point))))))
           results))
        (push (concat (car k) "\t" (string-join (nreverse results) " ")) lines))))
  (with-temp-file out
    (insert (format "%s\n" mode))
    (dolist (l (nreverse lines))
      (insert l "\n"))
    (cl-loop for e in errors for i from 0
             do (insert (format "e%d\t%s\n" i e)))))

;;; record.el ends here
