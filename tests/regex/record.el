;;; record.el --- record Emacs regexp matches for the noel corpus  -*- lexical-binding: t -*-

;; Usage: /opt/bin/emacs -Q --batch -l tests/regex/record.el CORPUS.jsonl...
;; For each case {"re", "text", "fold"} in a corpus file, searches TEXT
;; in a text-mode buffer with `re-search-forward' from the start, then
;; with `re-search-backward' from the end, and writes the matches (0-based
;; character offsets of the whole match and each group) or the error to
;; CORPUS.expected.jsonl, one line per case.

(require 'json)

(defun noel-regex--groups ()
  (let ((n (/ (length (match-data t)) 2)) acc)
    (dotimes (i n)
      (push (if (match-beginning i)
                (vector (1- (match-beginning i)) (1- (match-end i)))
              :null)
            acc))
    (vconcat (nreverse acc))))

(defun noel-regex--search (re forward)
  "All matches of RE, searching forward from the start or backward from the end."
  (goto-char (if forward (point-min) (point-max)))
  (let (acc (done nil))
    (while (and (not done)
                (if forward
                    (re-search-forward re nil t)
                  (re-search-backward re nil t)))
      (push (noel-regex--groups) acc)
      ;; An empty match would be found again: step past it.
      (when (= (match-beginning 0) (match-end 0))
        (if (if forward (eobp) (bobp))
            (setq done t)
          (forward-char (if forward 1 -1)))))
    (vconcat (nreverse acc))))

(defun noel-regex--case (c)
  (with-temp-buffer
    (text-mode)
    (insert (gethash "text" c))
    (let ((case-fold-search (eq (gethash "fold" c) t))
          (re (gethash "re" c)))
      (condition-case err
          (let ((fwd (noel-regex--search re t))
                (bwd (noel-regex--search re nil)))
            `((forward . ,fwd) (backward . ,bwd)))
        (invalid-regexp `((error . ,(cadr err))))))))

(dolist (file command-line-args-left)
  (let ((out (concat (file-name-sans-extension file) ".expected.jsonl"))
        (lines nil))
    (with-temp-buffer
      (insert-file-contents file)
      (dolist (line (split-string (buffer-string) "\n" t))
        (let ((c (json-parse-string line :false-object nil)))
          (push (json-serialize (noel-regex--case c)) lines))))
    (setq lines (nreverse lines))
    (with-temp-file out
      (insert (mapconcat #'identity lines "\n") "\n"))
    (message "Wrote %s (%d cases)" out (length lines))))
(setq command-line-args-left nil)
