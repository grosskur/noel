;;; emacs-faces.el --- dump the author's Emacs faces for a file -*- lexical-binding: t -*-

;; Usage: emacs -Q --batch -l tests/highlight/emacs-faces.el FILE OUT.json
;;
;; Opens FILE in the mode the author's init.el picks for it, using the
;; modes in ~/.emacs.d/lisp, fontifies it, and writes the face of every
;; character as JSON:
;;
;;   {"file": "cache.go", "mode": "go-mode",
;;    "faces": [[START, END, FACE], ...],
;;    "aliases": {FACE: FONT-LOCK-FACE, ...}, "invisible": [FACE, ...]}
;;
;; START and END are 0-based character offsets; characters without a face
;; are left out. FACE is the first face if there are several. For the
;; faces seen and all font-lock faces, "aliases" maps a face that looks
;; the same as a font-lock face to it: a mode's face to the font-lock face
;; it inherits from, and a font-lock face that only inherits another (as
;; `font-lock-doc-face' inherits `font-lock-string-face') to that one.
;; "invisible" lists the faces that have no attributes at all, so they
;; look like no face.
;;
;; `just highlight-dumps' runs this for every sample.

(require 'cl-lib)
(require 'json)

(setq font-lock-maximum-decoration t)
(setq-default indent-tabs-mode nil)
(global-font-lock-mode 1)

;; The modes and file associations of the author's init.el.
(add-to-list 'load-path (expand-file-name "~/.emacs.d/lisp"))
(add-to-list 'load-path (expand-file-name "~/.emacs.d/lisp/rust-mode/"))
(autoload 'bazel-mode "bazel-mode" nil t)
(add-to-list 'auto-mode-alist '("WORKSPACE$" . bazel-mode))
(add-to-list 'auto-mode-alist '("BUILD$" . bazel-mode))
(add-to-list 'auto-mode-alist '("\\.bazel$" . bazel-mode))
(add-to-list 'auto-mode-alist '("\\.bzl$" . bazel-mode))
(autoload 'go-mode "go-mode" nil t)
(add-to-list 'auto-mode-alist '("\\.go$" . go-mode))
(autoload 'typescript-mode "typescript-mode" nil t)
(add-to-list 'auto-mode-alist '("\\.ts$" . typescript-mode))
(add-to-list 'auto-mode-alist '("\\.tsx$" . typescript-mode))
(require 'yaml-mode)
(add-to-list 'auto-mode-alist '("\\.yml$" . yaml-mode))
(require 'protobuf-mode)
(add-to-list 'auto-mode-alist '("\\.proto$" . protobuf-mode))
(require 'terraform-mode)
(add-to-list 'auto-mode-alist '("\\.tf\\(vars\\)?\\'" . terraform-mode))
(require 'json-mode)
(add-to-list 'auto-mode-alist '("\\.json$" . json-mode))
(autoload 'rust-mode "rust-mode" nil t)
(add-to-list 'auto-mode-alist '("\\.rs\\'" . rust-mode))

(defun gmacs-faces--first (prop)
  "The first face named by the face property value PROP."
  (cond ((null prop) nil)
        ((symbolp prop) prop)
        ((and (consp prop) (keywordp (car prop))) 'anonymous-face)
        ((consp prop) (gmacs-faces--first (car prop)))))

(defun gmacs-faces--spec-attrs (clause)
  "The attribute plist of a defface spec CLAUSE."
  (let ((rest (cdr clause)))
    (if (and (consp rest) (null (cdr rest)) (listp (car rest)))
        (car rest)
      rest)))

(defun gmacs-faces--inherit (face)
  "The face FACE inherits from in its default spec, if just one."
  (let ((inherit (cl-some (lambda (c) (plist-get (gmacs-faces--spec-attrs c) :inherit))
                          (face-default-spec face))))
    (if (consp inherit) (car inherit) inherit)))

(defun gmacs-faces--font-lock-p (face)
  (and face (symbolp face) (string-prefix-p "font-lock-" (symbol-name face))))

(defun gmacs-faces--pure-alias (face)
  "The face FACE only inherits from, if its spec says nothing else."
  (let* ((spec (face-default-spec face))
         (parents (mapcar (lambda (c)
                            (let ((attrs (gmacs-faces--spec-attrs c)))
                              (and (= (length attrs) 2)
                                   (eq (car attrs) :inherit)
                                   (cadr attrs))))
                          spec)))
    (and spec
         (cl-every (lambda (p) (and p (symbolp p) (eq p (car parents)))) parents)
         (car parents))))

(defun gmacs-faces--alias (face)
  "The font-lock face that FACE looks the same as, or FACE."
  (let ((f face) (seen nil))
    ;; A mode's face: the font-lock face it inherits from.
    (while (and f (not (gmacs-faces--font-lock-p f)) (not (memq f seen)))
      (push f seen)
      (setq f (and (facep f) (gmacs-faces--inherit f))))
    (if (not (gmacs-faces--font-lock-p f))
        face
      ;; A font-lock face that only inherits another.
      (let ((next (gmacs-faces--pure-alias f)))
        (while (and (gmacs-faces--font-lock-p next) (not (memq next seen)))
          (push f seen)
          (setq f next next (gmacs-faces--pure-alias f))))
      f)))

(defun gmacs-faces--invisible-p (face)
  "Whether FACE has no attributes in any display, even inherited ones."
  (and (facep face)
       (cl-every (lambda (clause)
                   (let ((attrs (gmacs-faces--spec-attrs clause)))
                     (or (null attrs)
                         (and (equal (cl-remove :inherit attrs) (list (plist-get attrs :inherit)))
                              (gmacs-faces--invisible-p (plist-get attrs :inherit))))))
                 (face-default-spec face))))

(defun gmacs-faces-dump (file out)
  (find-file file)
  (font-lock-ensure)
  (let ((mode major-mode) (runs nil) (seen nil) (pos (point-min)))
    (while (< pos (point-max))
      (let* ((next (next-single-char-property-change
                    pos 'face nil (point-max)))
             (next (min next (next-single-char-property-change
                              pos 'font-lock-face nil (point-max))))
             (face (gmacs-faces--first (or (get-text-property pos 'face)
                                           (get-text-property pos 'font-lock-face)))))
        (when face
          (cl-pushnew face seen)
          (push (vector (1- pos) (1- next) (symbol-name face)) runs))
        (setq pos next)))
    (let* ((faces (cl-remove-duplicates
                   (append seen
                           (cl-remove-if-not #'gmacs-faces--font-lock-p (face-list)))))
           (aliases (cl-loop for f in faces
                             for a = (gmacs-faces--alias f)
                             unless (eq a f) collect (cons f a)))
           (invisible (cl-remove-if-not #'gmacs-faces--invisible-p faces)))
      (with-temp-file out
        (insert (json-encode
                 `((file . ,(file-name-nondirectory file))
                   (mode . ,(symbol-name mode))
                   (faces . ,(vconcat (nreverse runs)))
                   (aliases . ,(sort aliases (lambda (a b) (string< (car a) (car b)))))
                   (invisible . ,(vconcat (sort (mapcar #'symbol-name invisible)
                                                #'string<))))))
        (insert "\n")))))

(let ((file (pop command-line-args-left))
      (out (pop command-line-args-left)))
  (gmacs-faces-dump (expand-file-name file) (expand-file-name out)))
