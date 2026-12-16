;;; author.el --- the major modes noel follows, for its recorders -*- lexical-binding: t -*-

;; Test tooling only; nothing here is part of noel. The recorders
;; (tests/oracle/harness.el, tests/oracle-tty/harness-tty.el,
;; tests/highlight/emacs-faces.el, tests/imenu/record.el and the structure
;; recorder) load this file to open each language in the mode noel
;; follows (design §15): the tree-sitter mode `treesit-auto' picks, as in
;; the author's Emacs, or for a language Emacs has no mode for, the
;; package the author uses. Their settings are `emacs -Q''s; the
;; author's own are in their noel config, not here:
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

(defun author-enable-mode (mode)
  "Turn on MODE in the current buffer."
  (author-load-mode mode)
  (funcall mode))

(defun author-c-or-c++-mode ()
  "Turn on c-ts-mode or c++-ts-mode in a header, by what it holds.
`c-or-c++-mode' chooses, as it does for a `*.h' file in Emacs, and
`treesit-auto' has the tree-sitter mode stand for the one it chose."
  (let ((major-mode-remap-alist '((c-mode . c-ts-mode)
                                  (c++-mode . c++-ts-mode))))
    (c-or-c++-mode)))

(defconst author-auto-mode-alist
  '(("WORKSPACE\\'" . bazel-mode)
    ("BUILD\\'" . bazel-mode)
    ("\\.bazel\\'" . bazel-mode)
    ("\\.bzl\\'" . bazel-mode)
    ("\\.tf\\(vars\\)?\\'" . terraform-mode)
    ;; The tree-sitter modes treesit-auto picks.
    ("\\.\\(rbw?\\|ru\\|rake\\|thor\\|axlsx\\|jbuilder\\|rabl\\|gemspec\\|podspec\\)\\'" . ruby-ts-mode)
    ("/\\(Gem\\|Rake\\|Cap\\|Thor\\|Puppet\\|Berks\\|Brew\\|Fast\\|Vagrant\\|Guard\\|Pod\\)file\\'" . ruby-ts-mode)
    ("\\.\\(php[s345]?\\|phtml\\|inc\\|stub\\|php_cs\\(\\.dist\\)?\\)\\'" . php-ts-mode)
    ("\\.\\(exs?\\|elixir\\)\\'\\|/mix\\.lock\\'" . elixir-ts-mode)
    ("\\.[hl]?eex\\'" . heex-ts-mode)
    ("\\.py\\'" . python-ts-mode)
    ("\\.c\\'" . c-ts-mode)
    ("\\.h\\'" . author-c-or-c++-mode)
    ("\\.\\(cc\\|hh\\|[ch]\\(pp\\|xx\\|\\+\\+\\)\\|ii\\)\\'" . c++-ts-mode)
    ("\\.java\\'" . java-ts-mode)
    ("\\(?:/CMakeLists\\.txt\\|\\.cmake\\)\\'" . cmake-ts-mode)
    ("\\.lua\\'" . lua-ts-mode)
    ("\\.cs\\'" . csharp-ts-mode)
    ("\\.css\\'" . css-ts-mode)
    ("\\.[sx]?html?\\(\\.[a-zA-Z_]+\\)?\\'" . mhtml-ts-mode)
    ("\\.proto\\'" . protobuf-ts-mode)
    ("/go\\.mod\\'" . go-mod-ts-mode)
    ("/go\\.work\\'" . go-work-ts-mode)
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

;; Not a mode, but what both oracle harnesses do with a case's settings.
(defun author-set (name value)
  "Set the setting NAME to VALUE, which is in read syntax, as an init
file would: with its `custom-set' function if it has one (which turns a
minor mode on or off), else `set-default'."
  (let ((sym (intern name))
        (val (car (read-from-string value))))
    (funcall (or (get sym 'custom-set) #'set-default) sym val)))

(provide 'author)

;;; author.el ends here
