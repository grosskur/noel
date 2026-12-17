;;; record.el --- record the oracle Emacs's structure motion for noel -*- lexical-binding: t -*-

;; Test tooling only; nothing here is part of noel.  For each sample in
;; this directory, visit it in the Emacs mode the author uses for that
;; language, run each sexp, list, defun and paren command from every
;; position in the buffer, and write what happened to SAMPLE.expected.
;; crates/noel-syntax/tests/structure.rs runs the same commands on the
;; noel primitives and compares.  Run it from the repository root:
;;
;;   /opt/bin/emacs -Q --batch -l crates/noel-syntax/tests/structure/record.el
;;
;; The author's own modes (go-mode, rust-mode, typescript-mode,
;; yaml-mode) are loaded from ~/.emacs.d/lisp, as the author's init.el
;; does; the others are Emacs's built-in modes.
;;
;; SAMPLE.expected has one line per command: its name, a tab, and the
;; result from each position 1..point-max separated by spaces.  A result
;; is a position, `BEG,END' for a region, `HB,HE,TB,TE,M' for show-paren
;; data (`_' for nil, M is 1 for a mismatch), `-' for nil, or `eN' for
;; the Nth error, whose echo-area text is on a line `eN', a tab, and the
;; message.  Positions are Emacs's: 1-based character numbers.

;;; Code:

(require 'cl-lib)
(require 'paren)

(defconst record--emacs-revision
  (with-temp-buffer
    (insert-file-contents
     (expand-file-name "../../../../third_party/emacs-version.txt"
                       (file-name-directory (or load-file-name buffer-file-name))))
    (string-trim (buffer-string)))
  "The Emacs commit whose behavior record.el records.")

(unless (equal emacs-repository-version record--emacs-revision)
  (error "record.el needs Emacs %s, not %s"
         record--emacs-revision emacs-repository-version))

;; The author's modes, and the grammars for Emacs's tree-sitter ones.
(load (expand-file-name "../../../../tests/author.el"
                        (file-name-directory (or load-file-name buffer-file-name)))
      nil t)

(defconst record--dir
  (file-name-directory (or load-file-name buffer-file-name)))

(defconst record--samples
  '(("go.go" go-ts-mode)
    ("go-unbalanced.go" go-ts-mode)
    ("rust.rs" rust-ts-mode)
    ("typescript.ts" typescript-ts-mode)
    ("javascript.js" js-ts-mode)
    ("python.py" python-ts-mode)
    ("c.c" c-ts-mode)
    ("cpp.cpp" c++-ts-mode)
    ("java.java" java-ts-mode)
    ("cmake.cmake" cmake-ts-mode)
    ("lua.lua" lua-ts-mode)
    ("csharp.cs" csharp-ts-mode)
    ("css.css" css-ts-mode)
    ("html.html" html-ts-mode)
    ("mhtml.html" mhtml-ts-mode)
    ("json.json" json-ts-mode)
    ("yaml.yaml" yaml-ts-mode)
    ("toml.toml" toml-ts-mode)
    ("bash.sh" bash-ts-mode)
    ("ruby.rb" ruby-ts-mode)
    ("php.php" php-ts-mode)
    ("elixir.ex" elixir-ts-mode)
    ("heex.heex" heex-ts-mode)
    ("text.txt" text-mode)
    ("text-unbalanced.txt" text-mode))
  "Each sample, its mode, and buffer-local variables to set after it.")

(defconst record--commands
  `(("fs1" . ,(lambda () (forward-sexp 1)))
    ("fs-1" . ,(lambda () (forward-sexp -1)))
    ("fs2" . ,(lambda () (forward-sexp 2)))
    ("fs-2" . ,(lambda () (forward-sexp -2)))
    ("fl1" . ,(lambda () (forward-list 1)))
    ("fl-1" . ,(lambda () (forward-list -1)))
    ;; C-M-u and its negative: interactively, `backward-up-list' escapes
    ;; strings and doesn't cross them.
    ("ul-1" . ,(lambda () (up-list -1 t t)))
    ("ul-2" . ,(lambda () (up-list -2 t t)))
    ("ul1" . ,(lambda () (up-list 1 t t)))
    ("dl1" . ,(lambda () (down-list 1)))
    ("dl-1" . ,(lambda () (down-list -1)))
    ("bod1" . ,(lambda () (record--key "C-M-a" 1)))
    ("bod2" . ,(lambda () (record--key "C-M-a" 2)))
    ("bod-1" . ,(lambda () (record--key "C-M-a" -1)))
    ("eod1" . ,(lambda () (record--key "C-M-e" 1)))
    ("eod2" . ,(lambda () (record--key "C-M-e" 2)))
    ("eod-1" . ,(lambda () (record--key "C-M-e" -1)))
    ("md" . ,(lambda ()
               (record--key "C-M-h" nil)
               (format "%d,%d" (region-beginning) (region-end))))
    ("paren" . ,(lambda ()
                  (let ((d (funcall show-paren-data-function)))
                    (if (null d)
                        "-"
                      (mapconcat (lambda (x)
                                   (cond ((null x) "_")
                                         ((eq x t) "1")
                                         (t (format "%s" x))))
                                 d ",")))))
    ("blink" . ,#'record--blink))
  "Each command's name and a function that runs it at point.
The function's value is the result, or point when it isn't a string.")

(defun record--key (key arg)
  "Run the command KEY is bound to, interactively, with prefix ARG."
  (let* ((cmd (key-binding (kbd key)))
         (current-prefix-arg arg)
         (this-command cmd)
         (last-command nil))
    (call-interactively cmd)
    nil))

(defun record--blink ()
  "Where `blink-matching-open' finds the opener for the closer before point.
`-' when the character before point isn't a closer, else the opener's
position or `_', and `,1' for a mismatch.  This is the search that
`blink-matching-open' does, without its display."
  (if (or (bobp) (not (eq (syntax-class (syntax-after (1- (point)))) 5)))
      "-"
    (let* ((oldpos (point))
           (blinkpos
            (save-excursion
              (syntax-propertize (point))
              (condition-case ()
                  (progn
                    (forward-sexp -1)
                    (while (and (< (point) (1- oldpos))
                                (let ((code (syntax-after (point))))
                                  (or (eq (syntax-class code) 6)
                                      (eq (logand 1048576 (car code))
                                          1048576))))
                      (forward-char 1))
                    (point))
                (error nil))))
           (mismatch (funcall blink-matching-check-function blinkpos oldpos)))
      (format "%s%s" (or blinkpos "_") (if mismatch ",1" "")))))

(defun record--sample (file mode locals)
  "Record FILE in MODE, with LOCALS bound buffer-locally."
  (let ((errors nil)
        (lines nil))
    (with-temp-buffer
      (insert-file-contents (expand-file-name file record--dir))
      (author-enable-mode mode)
      (dolist (l locals)
        (set (make-local-variable (if (consp l) (car l) l))
             (if (consp l) (cadr l) nil)))
      (setq-local show-paren-when-point-inside-paren nil)
      (setq-local show-paren-when-point-in-periphery nil)
      (transient-mark-mode 1)
      (font-lock-ensure)
      (syntax-propertize (point-max))
      (dolist (c record--commands)
        (let ((results nil))
          (dotimes (i (point-max))
            (let ((pos (1+ i)))
              (goto-char pos)
              (set-marker (mark-marker) nil)
              (setq mark-active nil)
              (push
               (condition-case err
                   (let ((v (save-excursion
                              (let ((v (funcall (cdr c))))
                                (if (stringp v) v (format "%d" (point)))))))
                     v)
                 (error
                  (let* ((msg (error-message-string err))
                         (n (or (cl-position msg errors :test #'equal)
                                (progn (setq errors (append errors (list msg)))
                                       (1- (length errors))))))
                    (format "e%d" n))))
               results)))
          (push (concat (car c) "\t" (string-join (nreverse results) " "))
                lines))))
    (with-temp-file (expand-file-name (concat file ".expected") record--dir)
      (insert (format ";; Recorded by record.el with GNU Emacs %s (%s) in %s.\n"
                      emacs-version (substring emacs-repository-version 0 12) mode))
      (dolist (l (nreverse lines))
        (insert l "\n"))
      (cl-loop for e in errors for i from 0
               do (insert (format "e%d\t%s\n" i e))))))

(dolist (s record--samples)
  (message "recording %s" (car s))
  (record--sample (nth 0 s) (nth 1 s) (nth 2 s)))

;;; record.el ends here
