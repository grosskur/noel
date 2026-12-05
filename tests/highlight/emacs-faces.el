;;; emacs-faces.el --- dump the author's Emacs faces for a file -*- lexical-binding: t -*-

;; Usage: /opt/bin/emacs -Q --batch -l tests/highlight/emacs-faces.el FILE OUT.json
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
;; are left out. FACE is the first face if there are several, and for a
;; color shown on itself, as css-mode shows a CSS color, it is "swatch"
;; with the color ("swatch #3b82f6"). For the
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

;; The author's modes, and the grammars for Emacs's tree-sitter ones.
(load (expand-file-name "../author.el" (file-name-directory load-file-name)) nil t)

(defun noel-faces--hex (color)
  "COLOR, a hex color, with two digits for each of red, green and blue."
  (downcase (if (string-match-p "\\`#[[:xdigit:]]\\{3\\}\\'" color)
                (replace-regexp-in-string "[[:xdigit:]]" "\\&\\&" color)
              color)))

(defun noel-faces--anonymous (attrs)
  "The name for a face that is only its attributes, ATTRS.
A background with a foreground to read on it is a swatch, named for
the background.  The foreground isn't in the name: it is black or
white, whichever `readable-foreground-color' finds reads better on
the display's nearest color, and batch Emacs has eight to choose from."
  (let ((bg (plist-get attrs :background)))
    (if (and (stringp bg) (plist-get attrs :foreground))
        (intern (format "swatch %s" (noel-faces--hex bg)))
      'anonymous-face)))

(defun noel-faces--first (prop)
  "The first face named by the face property value PROP."
  (cond ((null prop) nil)
        ((symbolp prop) prop)
        ((and (consp prop) (keywordp (car prop))) (noel-faces--anonymous prop))
        ((consp prop) (noel-faces--first (car prop)))))

(defun noel-faces--spec-attrs (clause)
  "The attribute plist of a defface spec CLAUSE."
  (let ((rest (cdr clause)))
    (if (and (consp rest) (null (cdr rest)) (listp (car rest)))
        (car rest)
      rest)))

(defun noel-faces--inherit (face)
  "The face FACE inherits from in its default spec, if just one."
  (let ((inherit (cl-some (lambda (c) (plist-get (noel-faces--spec-attrs c) :inherit))
                          (face-default-spec face))))
    (if (consp inherit) (car inherit) inherit)))

(defun noel-faces--font-lock-p (face)
  (and face (symbolp face) (string-prefix-p "font-lock-" (symbol-name face))))

(defun noel-faces--pure-alias (face)
  "The face FACE only inherits from, if its spec says nothing else."
  (let* ((spec (face-default-spec face))
         (parents (mapcar (lambda (c)
                            (let ((attrs (noel-faces--spec-attrs c)))
                              (and (= (length attrs) 2)
                                   (eq (car attrs) :inherit)
                                   (cadr attrs))))
                          spec)))
    (and spec
         (cl-every (lambda (p) (and p (symbolp p) (eq p (car parents)))) parents)
         (car parents))))

(defun noel-faces--alias (face)
  "The font-lock face that FACE looks the same as, or FACE."
  (let ((f face) (seen nil))
    ;; A mode's face: the font-lock face it inherits from.
    (while (and f (not (noel-faces--font-lock-p f)) (not (memq f seen)))
      (push f seen)
      (setq f (and (facep f) (noel-faces--inherit f))))
    (if (not (noel-faces--font-lock-p f))
        face
      ;; A font-lock face that only inherits another.
      (let ((next (noel-faces--pure-alias f)))
        (while (and (noel-faces--font-lock-p next) (not (memq next seen)))
          (push f seen)
          (setq f next next (noel-faces--pure-alias f))))
      f)))

(defun noel-faces--invisible-p (face)
  "Whether FACE has no attributes in any display, even inherited ones."
  (and (facep face)
       (cl-every (lambda (clause)
                   (let ((attrs (noel-faces--spec-attrs clause)))
                     (or (null attrs)
                         (and (equal (cl-remove :inherit attrs) (list (plist-get attrs :inherit)))
                              (noel-faces--invisible-p (plist-get attrs :inherit))))))
                 (face-default-spec face))))

(defun noel-faces-dump (file out)
  (find-file file)
  (author-set-mode-for-file)
  (font-lock-ensure)
  (let ((mode major-mode) (runs nil) (seen nil) (pos (point-min)))
    (while (< pos (point-max))
      ;; Text properties only: an overlay's face isn't read, so its
      ;; changes mustn't end a run either (markdown-ts-mode puts one in
      ;; `markdown-ts-code-block', fixed-pitch, over a block's code).
      (let* ((next (next-single-property-change
                    pos 'face nil (point-max)))
             (next (min next (next-single-property-change
                              pos 'font-lock-face nil (point-max))))
             (face (noel-faces--first (or (get-text-property pos 'face)
                                           (get-text-property pos 'font-lock-face)))))
        (when face
          (cl-pushnew face seen)
          (push (vector (1- pos) (1- next) (symbol-name face)) runs))
        (setq pos next)))
    (let* ((faces (cl-remove-duplicates
                   (append seen
                           (cl-remove-if-not #'noel-faces--font-lock-p (face-list)))))
           (aliases (cl-loop for f in faces
                             for a = (noel-faces--alias f)
                             unless (eq a f) collect (cons f a)))
           (invisible (cl-remove-if-not #'noel-faces--invisible-p faces)))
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
  (noel-faces-dump (expand-file-name file) (expand-file-name out)))
