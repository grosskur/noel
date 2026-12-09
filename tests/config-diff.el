;;; config-diff.el --- an Emacs config's settings, as noel names them -*- lexical-binding: t -*-

;; Tooling for `just config-diff', which checks a noel config against the
;; Emacs config it was written from: loaded after that config, in batch,
;; this prints the Emacs value of each setting `noel --print-settings'
;; printed (the file $NOEL_SETTINGS names), in the same `KEY\tVALUE' form,
;; so the two can be compared line by line.
;;
;; - A setting prints as Emacs prints its value, with noel's numbers for
;;   the nil that some settings take (`truncate-partial-width-windows'
;;   0, `split-height-threshold' 65535, `compilation-window-height' 0).
;; - `LANG:NAME' is NAME in a buffer visiting a file of that language, in
;;   the mode the config picks, after its hooks; `indent-offset' is the
;;   mode's offset variable.
;; - `disabled:COMMAND' is whether COMMAND is disabled, `alias:NAME' what
;;   NAME is an alias for.
;;
;; Keys Emacs has no value for are left out, as are those batch Emacs
;; can't tell: settings noel has and Emacs doesn't, and modes batch Emacs
;; turns off (`transient-mark-mode').

;;; Code:

(require 'subr-x)
(require 'compile)
(require 'autorevert)
(require 'uniquify)
(require 'paren)

(defconst config-diff--files
  '(("bash" "a.sh" sh-basic-offset)
    ("c" "a.c" c-ts-mode-indent-offset)
    ("cpp" "a.cc" c-ts-mode-indent-offset)
    ("diff" "a.diff" nil)
    ("java" "A.java" java-ts-indent-offset)
    ("cmake" "CMakeLists.txt" cmake-ts-indent-offset)
    ("lua" "a.lua" lua-ts-indent-offset)
    ("csharp" "a.cs" csharp-ts-indent-offset)
    ("css" "a.css" css-indent-offset)
    ("html" "a.html" html-ts-indent-offset)
    ("mhtml" "a.html" html-ts-indent-offset)
    ("javascript" "a.js" js-indent-level)
    ("make" "Makefile" nil)
    ("markdown" "a.md" nil)
    ("python" "a.py" python-indent-offset)
    ("sql" "a.sql" nil)
    ("toml" "a.toml" toml-ts-mode-indent-offset)
    ("starlark" "BUILD" nil)
    ("go" "a.go" go-ts-indent-offset)
    ("typescript" "a.ts" typescript-ts-mode-indent-offset)
    ("tsx" "a.tsx" typescript-ts-mode-indent-offset)
    ("yaml" "a.yaml" nil)
    ("proto" "a.proto" protobuf-ts-mode-indent-offset)
    ("hcl" "a.hcl" hcl-indent-level)
    ("terraform" "a.tf" terraform-indent-level)
    ("json" "a.json" json-ts-mode-indent-offset)
    ("rust" "a.rs" rust-ts-mode-indent-offset)
    ("dockerfile" "Dockerfile" nil)
    ("gomod" "go.mod" go-ts-indent-offset)
    ("gowork" "go.work" go-ts-indent-offset)
    ("just" "justfile" nil)
    ("textproto" "a.textproto" nil)
    ("query" "queries/a.scm" nil)
    ("zig" "a.zig" nil)
    ("kotlin" "Main.kt" nil)
    ("swift" "a.swift" nil))
  "Each noel language's sample file name and its mode's offset variable.")

(defconst config-diff--skip
  '(transient-mark-mode inhibit-startup-screen compile-command
    enable-recursive-minibuffers)
  "Settings batch Emacs can't tell, noel sets apart from the config, or
noel can't follow (it has no recursive minibuffers).")

(defconst config-diff--nil-as
  '((truncate-partial-width-windows . 0)
    (split-height-threshold . 65535)
    (compilation-window-height . 0))
  "Settings noel gives a number where Emacs's is nil.")

(defun config-diff--print (v)
  "V as noel prints a setting's value."
  (cond ((eq v t) "t")
        ((null v) "nil")
        ((and (consp v) (seq-every-p #'stringp v))
         (concat "(" (mapconcat #'prin1-to-string v " ") ")"))
        ((stringp v) (prin1-to-string v))
        ((symbolp v) (symbol-name v))
        (t (format "%s" v))))

(defun config-diff--setting (sym)
  "SYM's default value as noel would print it, or nil if Emacs has none."
  (when (and (boundp sym) (not (memq sym config-diff--skip)))
    (let ((v (default-value sym)))
      (config-diff--print
       (or (and (null v) (alist-get sym config-diff--nil-as)) v)))))

;; Batch Emacs can't answer treesit-auto's question about installing a
;; missing grammar; without one, the language's other mode does.
(defvar treesit-auto-install)
(setq treesit-auto-install nil)

(defun config-diff--language (lang name)
  "NAME in a buffer of LANG, or nil."
  (when-let* ((entry (assoc lang config-diff--files)))
    (with-temp-buffer
      (setq buffer-file-name (expand-file-name (nth 1 entry) temporary-file-directory))
      (let ((inhibit-message t)
            (enable-local-variables nil))
        (condition-case nil (set-auto-mode) (t nil)))
      (pcase name
        ("tab-width" (format "%s" tab-width))
        ("indent-tabs-mode" (config-diff--print indent-tabs-mode))
        ("indent-offset"
         (when-let* ((var (nth 2 entry)))
           (when (boundp var) (format "%s" (symbol-value var)))))))))

(defun config-diff--value (key)
  "KEY's Emacs value, or nil if it has none to compare."
  (cond
   ((string-prefix-p "disabled:" key)
    (config-diff--print (and (get (intern (substring key 9)) 'disabled) t)))
   ((string-prefix-p "alias:" key)
    (let ((f (symbol-function (intern (substring key 6)))))
      (if (symbolp f) (config-diff--print f) "nil")))
   ((string-match "\\`\\([a-z]+\\):\\(.*\\)\\'" key)
    (config-diff--language (match-string 1 key) (match-string 2 key)))
   (t (config-diff--setting (intern key)))))

(with-temp-buffer
  (insert-file-contents (getenv "NOEL_SETTINGS"))
  (dolist (line (split-string (buffer-string) "\n" t))
    (let* ((key (car (split-string line "\t")))
           (v (config-diff--value key)))
      (when v
        (princ (format "%s\t%s\n" key v))))))

;;; config-diff.el ends here
