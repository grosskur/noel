;;; record.el --- dump imenu's index for a file -*- lexical-binding: t -*-

;; Usage: /opt/bin/emacs -Q --batch -l tests/imenu/record.el FILE MODE OUT.json
;;
;; Opens FILE in MODE, loading the author's modes from ~/.emacs.d/lisp,
;; or one of Emacs's tree-sitter modes with grammars from the directory
;; in $NOEL_EMACS_GRAMMARS, builds imenu's index and writes it as JSON:
;;
;;   {"file": "cache.go", "mode": "go-mode",
;;    "index": [{"name": NAME, "pos": POS},
;;              {"name": NAME, "items": [...]}, ...]}
;;
;; or, when imenu can't index the buffer, {"file": ..., "mode": ...,
;; "unavailable": MESSAGE}. POS is a 0-based character offset. The
;; `*Rescan*' entry is left out. `just imenu-dumps' runs this for every
;; sample in tests/imenu/samples.txt.

(require 'json)
(require 'imenu)

(add-to-list 'load-path (expand-file-name "~/.emacs.d/lisp"))
(add-to-list 'load-path (expand-file-name "~/.emacs.d/lisp/rust-mode"))
(when-let* ((dir (getenv "NOEL_EMACS_GRAMMARS")))
  (setq treesit-extra-load-path (list dir)))
(setq-default indent-tabs-mode nil)

(defun record--entry (entry)
  "ENTRY of an imenu index as a JSON object."
  (if (imenu--subalist-p entry)
      `((name . ,(car entry))
        (items . ,(vconcat (mapcar #'record--entry (cdr entry)))))
    (let ((pos (cdr entry)))
      `((name . ,(car entry))
        (pos . ,(1- (if (markerp pos) (marker-position pos) pos)))))))

(let* ((file (nth 0 command-line-args-left))
       (mode (intern (nth 1 command-line-args-left)))
       (out (expand-file-name (nth 2 command-line-args-left)))
       (result `((file . ,(file-name-nondirectory file))
                 (mode . ,(symbol-name mode)))))
  (setq command-line-args-left nil)
  (find-file file)
  (unless (fboundp mode)
    (require (or (alist-get mode '((go-dot-mod-mode . go-mode)))
                 (intern (replace-regexp-in-string "-mode\\'" ""
                                                   (symbol-name mode))))
             nil t))
  (unless (fboundp mode)
    (require mode))
  (funcall mode)
  ;; As in an interactive Emacs that has shown the whole buffer:
  ;; make-mode's index skips colons font-lock gave a face.
  (let ((noninteractive nil))
    (font-lock-mode 1))
  (font-lock-ensure)
  (condition-case err
      (let ((index (seq-remove (lambda (e) (equal e imenu--rescan-item))
                               (imenu--make-index-alist))))
        (setq result (append result
                             `((index . ,(vconcat (mapcar #'record--entry
                                                          (delq nil index))))))))
    (imenu-unavailable
     (setq result (append result `((unavailable . ,(cadr err)))))))
  (with-temp-file out
    (insert (json-encode result) "\n")))
