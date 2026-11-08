;;; record.el --- record what compilation-mode finds in tool output  -*- lexical-binding: t -*-

;; Usage: /opt/bin/emacs -Q --batch -l tests/compile/record.el FILE...
;;
;; A FILE NAME.txt is a fixture: tool output after leading lines starting
;; with ";;" that describe it. The output goes into a buffer in
;; `compilation-mode', with the rules of the author's rust-mode added (see
;; below), which parses and fontifies it, and NAME.expected.jsonl gets one
;; JSON object per line:
;;
;;   {"text": LINE,
;;    "messages": [{"range": [0, 12], "rule": "gnu", "type": 2,
;;                  "file": "a.c", "dir": null, "line": 3, "col": 5,
;;                  "end_line": null, "end_col": null},
;;                 {"range": [27, 35], "directory": ["/src/lib"]}, ...],
;;    "faces": [[START, END, [FACE, ...]], ...]}
;;
;; "messages" lists the `compilation-message' properties on the line in
;; order, with the part of the line each covers: an error message, with
;; its rule, type (2 error, 1 warning, 0 info), file name as written, the
;; directory it is relative to (from make's directory messages), and the
;; line and column numbers as written, except that END_COL is one more,
;; as Emacs stores it; or a directory change, with the directory stack
;; after it, innermost first. "faces" gives the face each run of
;; characters shows, the `face' property if present, else
;; `font-lock-face', as a list of face names and anonymous faces. RANGE,
;; START and END are 0-based character offsets in the line.
;;
;; A FILE NAME.jsonl is an SGR corpus: each line is {"name": NAME,
;; "chunks": [STRING, ...]}. The chunks are inserted one at a time at the
;; end of a buffer, as process output arrives, each followed by
;; `ansi-color-compilation-filter' (which the oracle Emacs doesn't put in
;; `compilation-filter-hook' by default, but design §18 asks for), and
;; NAME.expected.jsonl gets {"name": NAME, "text": TEXT, "faces": FACES}
;; with the final buffer text and faces, in character offsets.
;;
;; `just compile-oracle' runs this on every fixture and corpus.

(require 'compile)
(require 'ansi-color)
(require 'json)

;; The author's init.el autoloads rust-mode, which loads rust-compile.el,
;; whose rules for rustc and cargo output (`-->' lines, panics) go at the
;; front of `compilation-error-regexp-alist', before the oracle Emacs's
;; own `rust' and `rust-panic' rules. Design §18 wants them, so the
;; fixtures are recorded with them.
(load (expand-file-name "~/.emacs.d/lisp/rust-mode/rust-compile.el") nil t)

(defun noel-compile--face-list (face)
  "FACE, a face property value, as a list of JSON-ready face entries."
  (cond ((null face) nil)
        ((symbolp face) (list (symbol-name face)))
        ((stringp face) (list face))
        ((keywordp (car face))
         ;; An anonymous face: a plist of attributes.
         (let (acc)
           (while face
             (push (cons (intern (substring (symbol-name (car face)) 1))
                         (format "%s" (cadr face)))
                   acc)
             (setq face (cddr face)))
           (list (nreverse acc))))
        (t (apply #'append (mapcar #'noel-compile--face-list face)))))

(defun noel-compile--runs (beg end face-at)
  "Runs of equal faces between BEG and END, as [START END FACES] offsets from BEG."
  (let ((pos beg) acc)
    (while (< pos end)
      (let ((face (funcall face-at pos))
            (next (1+ pos)))
        (while (and (< next end) (equal (funcall face-at next) face))
          (setq next (1+ next)))
        (when face
          (push (vector (- pos beg) (- next beg) (vconcat face)) acc))
        (setq pos next)))
    (vconcat (nreverse acc))))

(defun noel-compile--display-face (pos)
  (noel-compile--face-list
   (or (get-text-property pos 'face)
       (get-text-property pos 'font-lock-face))))

(defun noel-compile--json-or-null (v) (if v v :null))

(defun noel-compile--message (msg beg end bol)
  "MSG, a `compilation-message' on BEG..END of the line at BOL, as JSON."
  (let ((loc (compilation--message->loc msg))
        (end-loc (compilation--message->end-loc msg))
        (range (vector (- beg bol) (- end bol))))
    (if (null loc)
        (let ((stack (get-text-property beg 'compilation-directory)))
          `((range . ,range)
            (directory . ,(vconcat (delq nil (copy-sequence stack))))))
      (let ((fs (compilation--loc->file-struct loc)))
        `((range . ,range)
          (rule . ,(noel-compile--json-or-null
                    (and (compilation--message->rule msg)
                         (symbol-name (compilation--message->rule msg)))))
          (type . ,(compilation--message->type msg))
          (file . ,(let ((f (caar fs))) (if (stringp f) f (format "%s" f))))
          (dir . ,(noel-compile--json-or-null (cadr (car fs))))
          (line . ,(noel-compile--json-or-null (compilation--loc->line loc)))
          (col . ,(noel-compile--json-or-null (compilation--loc->col loc)))
          (end_line . ,(noel-compile--json-or-null
                        (and end-loc (compilation--loc->line end-loc))))
          (end_col . ,(noel-compile--json-or-null
                       (and end-loc (compilation--loc->col end-loc)))))))))

(defun noel-compile--line-messages (bol eol)
  "The messages on the line BOL..EOL, each with the part of it they cover."
  (let ((pos bol) acc)
    (while (< pos eol)
      (let ((msg (get-text-property pos 'compilation-message))
            (next (next-single-property-change pos 'compilation-message nil eol)))
        (when msg
          (push (noel-compile--message msg pos next bol) acc))
        (setq pos next)))
    (vconcat (nreverse acc))))

(defun noel-compile--fixture-body (file)
  "FILE's contents without its leading \";;\" description lines."
  (with-temp-buffer
    (let ((coding-system-for-read 'utf-8-unix))
      (insert-file-contents file))
    (goto-char (point-min))
    (while (looking-at ";;")
      (forward-line 1))
    (buffer-substring-no-properties (point) (point-max))))

(defun noel-compile--record-fixture (file)
  (let ((body (noel-compile--fixture-body file))
        (lines nil))
    (with-current-buffer (get-buffer-create "*compilation*")
      (erase-buffer)
      (setq default-directory "/home/user/src/")
      (insert body)
      (compilation-mode)
      ;; font-lock-mode won't turn on in batch unless it thinks it's
      ;; interactive. On, it makes `font-lock-face' count as `face', which
      ;; keeps keywords without OVERRIDE off a message's text, as on a
      ;; terminal.
      (let ((noninteractive nil))
        (font-lock-mode 1))
      (compilation--ensure-parse (point-max))
      (font-lock-ensure)
      (goto-char (point-min))
      (while (not (eobp))
        (let ((beg (line-beginning-position))
              (end (line-end-position)))
          (push `((text . ,(buffer-substring-no-properties beg end))
                  (messages . ,(noel-compile--line-messages beg end))
                  (faces . ,(noel-compile--runs
                             beg end #'noel-compile--display-face)))
                lines)
          (forward-line 1)))
      (kill-buffer))
    (nreverse lines)))

(defun noel-compile--record-sgr-case (case)
  (with-temp-buffer
    (setq-local ansi-color-context-region nil)
    (dolist (chunk (append (gethash "chunks" case) nil))
      (goto-char (point-max))
      (let ((compilation-filter-start (point)))
        (insert chunk)
        (ansi-color-compilation-filter)))
    `((name . ,(gethash "name" case))
      (text . ,(buffer-string))
      (faces . ,(noel-compile--runs
                 (point-min) (point-max)
                 (lambda (pos)
                   (noel-compile--face-list (get-char-property pos 'face))))))))

(defun noel-compile--record-sgr (file)
  (with-temp-buffer
    (let ((coding-system-for-read 'utf-8-unix))
      (insert-file-contents file))
    (mapcar (lambda (line)
              (noel-compile--record-sgr-case
               (json-parse-string line :false-object nil)))
            (split-string (buffer-string) "\n" t))))

(dolist (file command-line-args-left)
  (let* ((records (if (string-suffix-p ".jsonl" file)
                      (noel-compile--record-sgr file)
                    (noel-compile--record-fixture file)))
         (out (concat (file-name-sans-extension file) ".expected.jsonl")))
    (let ((coding-system-for-write 'utf-8-unix))
      (with-temp-file out
        (dolist (r records)
          (let ((json (json-serialize r)))
            (insert (if (multibyte-string-p json)
                        json
                      (decode-coding-string json 'utf-8))
                    "\n")))))
    (message "Wrote %s (%d lines)" out (length records))))
(setq command-line-args-left nil)
