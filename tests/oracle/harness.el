;;; harness.el --- Emacs batch oracle for noel -*- lexical-binding: t -*-

;; Runs one oracle case (design §24.4, tests/oracle/README.md) in the
;; oracle Emacs, built from the commit pinned in
;; third_party/emacs-version.txt, and writes what happened as JSON:
;;
;;   /opt/bin/emacs -Q --batch -l tests/oracle/harness.el CASE.case OUT.json </dev/null
;;
;; The case's files are created in a fresh directory under /tmp, the first
;; one is visited, and the keys are queued in `unread-command-events'.
;; Loading this file then returns to Emacs's startup code with the Lisp
;; variable `noninteractive' cleared, so instead of exiting, Emacs enters
;; its ordinary top-level command loop (recursion depth 0) and runs the
;; keys as if they were typed: undo boundaries, `last-command', undo
;; amalgamation and transient-mark deactivation are all Emacs's own.  When
;; a command finishes and no keys are left, `post-command-hook' writes
;; OUT.json and exits.
;;
;; Batch Emacs differs from an interactive one in ways that matter here,
;; and the harness makes up each difference; tests/oracle/README.md lists
;; them.  In short: the minibuffer is made to read from the queued keys
;; rather than stdin; the echo area, which batch Emacs lacks, is recorded
;; as an interactive Emacs would show it; errors are reported as the
;; interactive handler does instead of killing Emacs; the queued keys
;; behave like keys typed one at a time (not discarded on errors, not read
;; by a running keyboard macro, and `sit-for' times out once they run out);
;; `ding' ends a running macro; `kill-buffer' asks about modified buffers;
;; and `next-line' and `previous-line' move by logical lines, adjusted to
;; match screen lines, since batch Emacs has no display.
;;
;; If the keys run out while Emacs waits for input outside the command
;; loop (a key sequence left unfinished, or a prompt read with `read-event'
;; such as `save-some-buffers' asks), an idle timer notices and the case
;; fails with exit status 3 instead of hanging.  OUT.json is only written
;; when the case ran to completion.

;;; Code:

(require 'subr-x)

;; Tree-sitter grammars for the oracle Emacs's own modes, such as
;; markdown-ts-mode, which `just oracle' builds.
(when-let* ((dir (getenv "NOEL_EMACS_GRAMMARS")))
  (setq treesit-extra-load-path (list dir)))

(defconst harness--emacs-revision
  (with-temp-buffer
    (insert-file-contents
     (expand-file-name "../../third_party/emacs-version.txt"
                       (file-name-directory (or load-file-name buffer-file-name))))
    (string-trim (buffer-string)))
  "The Emacs commit whose behavior the oracle records.")

(defvar harness--case-file nil "The case file being run.")
(defvar harness--out-file nil "Where to write the JSON result.")
(defvar harness--dir nil "The case's temporary directory, without a final slash.")
(defvar harness--state-dir nil
  "A temporary directory for files Emacs keeps between sessions, such as
the list of known projects, so the case neither reads nor writes the
user's.")
(defvar harness--finished nil "Non-nil once the result is written or the case failed.")
(defvar harness--started nil "Non-nil once the keys are queued.")

(defvar harness--message nil
  "What the echo area (or the end of an active minibuffer) shows, or nil.")
(defvar harness--echo nil
  "What `current-message' would return in an interactive Emacs.")
(defvar harness--inhibit-capture nil
  "Non-nil while messages must not change `harness--message'.")
(defvar harness--printing nil
  "Non-nil while output printed to the echo area is accumulating.")
(defvar harness--fake-macro nil
  "Non-nil while `executing-kbd-macro' is bound to enter the minibuffer.")

;;;; Failing

(defun harness--fail (fmt &rest args)
  "Report a failed case on stderr and exit with status 3."
  (unless harness--finished
    (setq harness--finished t)
    (princ (format "harness: %s: %s\n"
                   (or harness--case-file "?")
                   (apply #'format fmt args))
           #'external-debugging-output)
    (harness--cleanup)
    (kill-emacs 3)))

(defun harness--cleanup ()
  (when (and harness--dir (file-directory-p harness--dir)
             (not (getenv "NOEL_ORACLE_KEEP")))
    (ignore-errors (delete-directory harness--dir t)))
  (when (and harness--state-dir (file-directory-p harness--state-dir))
    (ignore-errors (delete-directory harness--state-dir t))))

;;;; Case files (keep in sync with `Case::parse' in crates/noel-oracle)

(defun harness--read-file (file)
  (with-temp-buffer
    (let ((coding-system-for-read 'utf-8-unix))
      (insert-file-contents file))
    (buffer-string)))

(defvar harness--parse nil
  "Parser state while reading a case file: a plist.")

(defun harness--parse-error (lineno msg)
  (error "%s:%d: %s" harness--case-file lineno msg))

(defun harness--parse-header (line lineno)
  "Handle the section header LINE (after the \"--- \")."
  (let* ((header (string-trim-right line))
         (sp (string-search " " header))
         (kind (if sp (substring header 0 sp) header))
         (arg (if sp (substring header (1+ sp)) "")))
    (pcase kind
      ("file"
       (when (or (string-empty-p arg)
                 (string-prefix-p "/" arg)
                 (member ".." (split-string arg "/")))
         (harness--parse-error lineno (format "bad file path %S" arg)))
       (push (cons arg "") (plist-get harness--parse :files))
       (setf (plist-get harness--parse :file-done) nil
             (plist-get harness--parse :section) 'file))
      ("keys" (setf (plist-get harness--parse :section) 'keys))
      ("mode"
       (unless (string-match-p "\\`[a-z0-9-]+-mode\\'" arg)
         (harness--parse-error lineno (format "bad mode %S" arg)))
       (setf (plist-get harness--parse :mode) arg
             (plist-get harness--parse :section) 'done))
      ("size"
       (unless (string-match-p "\\`[0-9]+x[0-9]+\\'" arg)
         (harness--parse-error lineno (format "bad size %S" arg)))
       (setf (plist-get harness--parse :section) 'done))
      (_ (harness--parse-error lineno (format "unknown section %S" kind))))))

(defun harness--parse-file-line (line lineno)
  "Append LINE to the current file, handling <point>, <mark> and <eof>."
  (let* ((files (plist-get harness--parse :files))
         (file (car files))
         (first (null (cdr files)))
         (rest line))
    (while rest
      (let ((found nil))
        (dolist (m '("<point>" "<mark>" "<eof>"))
          (let ((at (string-search m rest)))
            (when (and at (or (null found) (< at (car found))))
              (setq found (cons at m)))))
        (if (null found)
            (setcdr file (concat (cdr file) rest))
          (let ((at (car found)) (m (cdr found)))
            (setcdr file (concat (cdr file) (substring rest 0 at)))
            (setq rest (substring rest (+ at (length m))))
            (when (and (not first) (not (equal m "<eof>")))
              (harness--parse-error
               lineno (format "%s is only allowed in the first file" m)))
            (pcase m
              ("<point>" (setf (plist-get harness--parse :point) (length (cdr file))))
              ("<mark>" (setf (plist-get harness--parse :mark) (length (cdr file))))
              (_
               (unless (string-blank-p rest)
                 (harness--parse-error lineno "text after <eof>"))
               (setf (plist-get harness--parse :file-done) t)
               (setq found nil rest nil)))))
        (unless found (setq rest nil))))))

(defun harness--parse-case (src)
  "Parse the case file text SRC, as `Case::parse' in crates/noel-oracle does.
Return a plist with :description, :files (a list of (PATH . CONTENTS)),
:point and :mark (0-based character offsets into the first file, or nil),
and :keys."
  (setq harness--parse (list :section 'preamble :description "" :files nil
                             :point nil :mark nil :keys nil :file-done nil
                             :mode nil))
  (let ((pos 0) (len (length src)) (lineno 0))
    (while (< pos len)
      (let* ((nl (string-search "\n" src pos))
             (end (if nl (1+ nl) len))
             (line (substring src pos end)))
        (setq pos end lineno (1+ lineno))
        (if (string-prefix-p "--- " line)
            (harness--parse-header (substring line 4) lineno)
          (pcase (plist-get harness--parse :section)
            ('preamble
             (cond ((string-prefix-p "#" line)
                    (let ((d (plist-get harness--parse :description)))
                      (setf (plist-get harness--parse :description)
                            (concat d (if (string-empty-p d) "" " ")
                                    (string-trim (substring line 1))))))
                   ((not (string-blank-p line))
                    (harness--parse-error lineno "text before the first section"))))
            ('file
             (if (plist-get harness--parse :file-done)
                 (unless (string-blank-p line)
                   (harness--parse-error lineno "text after <eof>"))
               (harness--parse-file-line line lineno)))
            ('keys
             (let ((l (string-trim line)))
               (unless (string-empty-p l)
                 (push l (plist-get harness--parse :keys)))))
            ('done
             (unless (string-blank-p line)
               (harness--parse-error lineno "unexpected text"))))))))
  (list :description (plist-get harness--parse :description)
        :files (reverse (plist-get harness--parse :files))
        :point (plist-get harness--parse :point)
        :mark (plist-get harness--parse :mark)
        :mode (plist-get harness--parse :mode)
        :keys (string-join (reverse (plist-get harness--parse :keys)) " ")))

(defvar harness--mode-features '((go-dot-mod-mode . go-mode))
  "Modes defined in a file not named after them.")

(defun harness--enable-mode (mode)
  "Turn on major MODE, loading the author's modes from ~/.emacs.d/lisp."
  (unless (fboundp mode)
    (add-to-list 'load-path (expand-file-name "~/.emacs.d/lisp"))
    (add-to-list 'load-path (expand-file-name "~/.emacs.d/lisp/rust-mode"))
    ;; Some of the author's modes have no lexical-binding cookie, which
    ;; Emacs 31 warns about in a *Warnings* buffer the case would record.
    (let ((warning-inhibit-types '((files missing-lexbind-cookie))))
      (require (or (alist-get mode harness--mode-features)
                   (intern (replace-regexp-in-string "-mode\\'" "" (symbol-name mode))))
               nil t)
      (unless (fboundp mode)
        (require mode))))
  (funcall mode)
  (harness--author-mode-hook mode))

(defun harness--author-mode-hook (mode)
  "Do what the author's init.el hooks do in MODE, where it affects editing."
  (pcase mode
    ('typescript-mode (setq typescript-indent-level 2))
    ('yaml-mode (define-key yaml-mode-map "\C-m" #'newline-and-indent))
    ('protobuf-mode
     (c-add-style "my-style" '((c-basic-offset . 2) (indent-tabs-mode . nil)) t))
    ('json-mode
     (setq-local js-indent-level 2)
     (setq tab-width 2))))

(defun harness--parse-keys (keys)
  "The events for KEYS, in `kbd' notation.
Each word is parsed on its own: given a whole sequence that starts with
\"C-x (\" and ends with \"C-x )\", `kbd' would drop those keys."
  (mapcan (lambda (word) (listify-key-sequence (kbd word)))
          (split-string keys)))

;;;; Settings: Emacs defaults plus the author's init.el (design §2.3)

(defvar compilation-ask-about-save)
(defvar compilation-read-command)

(defun harness--apply-settings ()
  (set-language-environment "UTF-8")
  (prefer-coding-system 'utf-8)
  ;; Every buffer is in text mode.
  (setq auto-mode-alist '(("" . text-mode))
        interpreter-mode-alist nil
        magic-mode-alist nil
        magic-fallback-mode-alist nil
        enable-local-variables nil
        enable-dir-local-variables nil
        initial-major-mode 'text-mode
        initial-scratch-message nil)
  (setq-default major-mode 'text-mode)
  (setq-default indent-tabs-mode nil
                tab-width 4
                fill-column 76
                require-final-newline nil)
  (setq mode-require-final-newline nil
        make-backup-files nil
        create-lockfiles nil
        auto-save-default nil
        auto-save-list-file-prefix nil
        next-line-add-newlines nil
        kill-ring-max 120
        inhibit-startup-message t
        inhibit-startup-screen t
        use-dialog-box nil
        compilation-ask-about-save nil
        compilation-read-command nil
        ;; `compile-command''s default depends on the number of processors;
        ;; recordings are made as on a machine with 4, as noel's tests run.
        compile-command (format "make -k -j%d " (ceiling 4 1.5))
        user-emacs-directory-warning nil
        ;; No known projects, and none remembered in ~/.emacs.d.
        project-list-file (expand-file-name "projects" harness--state-dir)
        ;; No clipboard in batch.
        interprogram-cut-function nil
        interprogram-paste-function nil)
  (fset 'yes-or-no-p 'y-or-n-p)
  (defalias 'qrr 'query-replace-regexp)
  (put 'upcase-region 'disabled nil)
  (put 'downcase-region 'disabled nil)
  (menu-bar-mode -1)
  (transient-mark-mode 1)
  (column-number-mode 1)
  (line-number-mode 1)
  ;; init.el's (display-time).
  (display-time-mode 1)
  ;; Toggling a global minor mode interactively loads cus-start, which in
  ;; batch prints notes about built-in variables this build lacks.
  (let ((inhibit-message t))
    (require 'cus-start)))

;;;; Messages

(defun harness--bracket (text)
  "TEXT as `set-minibuffer-message' shows it, without the leading spaces."
  (string-trim-left
   (if (string-match-p "\\` *\\[.+\\]\\'" text) text (concat " [" text "]"))))

(defun harness--show (text)
  "Record that a message showing TEXT was posted, as `message' does."
  (unless (or harness--inhibit-capture inhibit-message)
    (setq harness--printing nil)
    (cond
     ((or (null text) (equal text "")
          ;; While a keyboard macro runs, a message clears the echo area
          ;; but isn't shown.
          (and executing-kbd-macro (not harness--fake-macro)))
      (setq harness--message nil harness--echo nil))
     ((active-minibuffer-window)
      ;; `set-minibuffer-message' shows it after the minibuffer contents.
      (setq harness--message (harness--bracket text) harness--echo nil))
     (t (setq harness--message text harness--echo text)))))

(defun harness--print-char (c)
  "Print C to the echo area, as `standard-output' t does interactively."
  (unless (or harness--inhibit-capture
              (and executing-kbd-macro (not harness--fake-macro)))
    (unless harness--printing
      (setq harness--message "" harness--printing t))
    (setq harness--message (concat harness--message (string c))
          harness--echo harness--message)))

(defun harness--message-advice (orig &rest args)
  (let ((s (apply orig args)))
    (harness--show s)
    s))

(defun harness--minibuffer-message-advice (orig msg &rest args)
  (if (or harness--inhibit-capture
          (and executing-kbd-macro (not harness--fake-macro)))
      (apply orig msg args)
    (let ((text (if (minibufferp (current-buffer) t)
                    ;; Mirror how `minibuffer-message' builds the overlay text.
                    (let ((m (if (and (null args)
                                      (string-match-p "\\` *\\[.+\\]\\'" msg))
                                 msg
                               (concat " [" msg "]"))))
                      (string-trim-left (if args (apply #'format-message m args) m)))
                  (if args (apply #'format-message msg args) msg))))
      (prog1 (let ((harness--inhibit-capture t))
               (apply orig msg args))
        ;; The message stays up until the next key (or its timeout, but
        ;; the oracle records it as the command's message).
        (setq harness--message (and (not (string-empty-p text)) text)
              harness--echo nil)))))

(defun harness--current-message-advice (&rest _)
  harness--echo)

(defun harness--write-region-advice (_start _end filename &optional append visit
                                            &rest _)
  ;; The C code skips this message in batch mode.
  (when (or (null visit) (eq visit t) (stringp visit))
    (harness--show
     (format-message (cond ((numberp append) "Updated %s")
                           (append "Added to %s")
                           (t "Wrote %s"))
                     (expand-file-name (if (stringp visit) visit filename))))))

(defun harness--start-kbd-macro-advice (append &rest _)
  (harness--show (if append "Appending to kbd macro..." "Defining kbd macro...")))

(defun harness--end-kbd-macro-advice (&rest _)
  ;; Shown before a repeat count runs the macro again.
  (when defining-kbd-macro
    (harness--show "Keyboard macro defined")))

;;;; Errors, the bell, and discarded input

(defun harness--command-error (data context _caller)
  "Report an error as the interactive `command-error-default-function' does."
  (if (memq 'minibuffer-quit (get (car data) 'error-conditions))
      (ding t)
    (discard-input)
    (ding))
  (let ((text (concat context (error-message-string data))))
    (when (equal text "Error reading from stdin")
      (harness--fail "Emacs read the minibuffer from stdin"))
    (when (string-search "harness--" text)
      (harness--fail "error in the harness: %s" text))
    (unless harness--inhibit-capture
      (setq harness--message text harness--echo text))))

(defun harness--ding-advice (&optional arg)
  ;; Interactively, the bell ends a running keyboard macro.
  (when (and (null arg) executing-kbd-macro (not harness--fake-macro))
    (user-error "Keyboard macro terminated by a command ringing the bell"))
  nil)

(defun harness--discard-input-advice (orig &rest args)
  ;; Keep the queued keys: they stand for keys typed one at a time.
  (let ((keys unread-command-events))
    (prog1 (apply orig args)
      (setq unread-command-events keys))))

(defun harness--sit-for-advice (orig seconds &optional nodisp)
  (if (and harness--started (null unread-command-events)
           (not executing-kbd-macro))
      ;; Nothing more will be typed: the wait times out.
      t
    (funcall orig seconds nodisp)))

;;;; Keyboard macros

(defvar harness--hidden-keys nil
  "Queued keys hidden while a keyboard macro runs, or nil.")

(defun harness--run-macro-advice (orig &rest args)
  ;; While a macro runs, Emacs reads `unread-command-events' before the
  ;; macro, but typed-ahead keys only after it.  Hide the queue so the
  ;; macro's commands don't eat keys meant for after it.
  (if (or harness--hidden-keys (not harness--started))
      (apply orig args)
    (setq harness--hidden-keys (or unread-command-events '(none))
          unread-command-events nil)
    (unwind-protect
        (apply orig args)
      (setq unread-command-events
            (append unread-command-events
                    (unless (equal harness--hidden-keys '(none))
                      harness--hidden-keys))
            harness--hidden-keys nil))))

;;;; Screen-line motion

;; `next-line' and `previous-line' move by screen lines, which needs the
;; display code that batch Emacs lacks (`posn-at-point' is nil and
;; `vertical-motion' ignores the goal column).  The harness moves by
;; logical lines instead, which is the same for lines narrower than the
;; window except in two places, fixed here.

(defun harness--line-move-to-column-advice (col)
  ;; When the goal column falls inside a tab or a wide character, point
  ;; goes to the character covering it on the screen, while
  ;; `move-to-column' goes past it.
  (when (and (> col 0) (> (current-column) col) (not (bolp)))
    (backward-char)))

(defun harness--line-move-1-advice (orig arg &optional noerror to-end)
  ;; Moving up past the first line, screen-line motion moves as far as it
  ;; can at the goal column and then signals; logical motion would first
  ;; go to the beginning of the line.
  (let ((above (1- (line-number-at-pos))))
    (if (or (>= arg 0) (>= above (- arg)))
        (funcall orig arg noerror to-end)
      ;; With 0 lines this still sets `temporary-goal-column'.
      (funcall orig (- above) t to-end)
      (unless noerror
        (signal 'beginning-of-buffer nil)))))

;; Without redisplay, `pos-visible-in-window-p' is always nil.  Cases are
;; small and batch Emacs never scrolls, so a position is visible when it is
;; within the window's height from the window start.
(defun harness--pos-visible-advice (orig &optional pos window partially)
  (let ((w (or window (selected-window))))
    (if (or partially (not (window-live-p w)))
        (funcall orig pos window partially)
      (with-current-buffer (window-buffer w)
        (let ((pos (cond ((eq pos t) (window-end w))
                         (pos)
                         ((eq w (selected-window)) (point))
                         (t (window-point w))))
              (start (window-start w)))
          (and (>= pos start)
               (< (count-lines start (save-excursion
                                       (goto-char pos)
                                       (line-beginning-position)))
                  (window-body-height w))))))))

;;;; Killing modified buffers

(defun harness--kill-buffer-advice (orig &optional buffer-or-name)
  ;; The C code asks about killing a modified file buffer only when it is
  ;; interactive, which batch Emacs never is.  Ask where it would: after
  ;; the query functions.
  (let ((buf (if buffer-or-name (get-buffer buffer-or-name) (current-buffer))))
    (if (or (not (buffer-live-p buf))
            executing-kbd-macro
            (not (with-current-buffer buf
                   (and buffer-file-name (buffer-modified-p)))))
        (funcall orig buffer-or-name)
      (with-current-buffer buf
        (and (run-hook-with-args-until-failure 'kill-buffer-query-functions)
             (kill-buffer--possibly-save buf)
             (let ((kill-buffer-query-functions nil))
               (funcall orig buf)))))))

;;;; The real minibuffer in batch mode

(defun harness--minibuffer-advice (orig &rest args)
  (if executing-kbd-macro
      (apply orig args)
    (let ((executing-kbd-macro t)
          (harness--fake-macro t))
      (apply orig args))))

(defun harness--minibuffer-setup ()
  (when harness--fake-macro
    (setq executing-kbd-macro nil
          harness--fake-macro nil))
  ;; Entering the minibuffer clears the echo area.
  (setq harness--message nil harness--echo nil harness--printing nil))

;;;; Results

(defun harness--scrub (s)
  "S with the case directory replaced by <dir>."
  (if (and s harness--dir)
      (string-replace harness--dir "<dir>" s)
    s))

(defun harness--scrub-pos (text pos)
  "The 1-based position in the scrubbed TEXT that is POS in TEXT."
  (1+ (length (harness--scrub (substring text 0 (1- pos))))))

(defun harness--json-string (s)
  (concat "\""
          (mapconcat
           (lambda (c)
             (pcase c
               (?\" "\\\"") (?\\ "\\\\") (?\n "\\n") (?\t "\\t") (?\r "\\r")
               (?\b "\\b") (?\f "\\f")
               (_ (if (< c #x20) (format "\\u%04x" c) (string c)))))
           s "")
          "\""))

(defun harness--json (value indent)
  "VALUE as indented JSON.
Objects are (:object (KEY . VALUE)...), arrays are vectors, and :null,
:false and t are null, false and true."
  (let ((pad (make-string (+ indent 2) ?\s))
        (end (make-string indent ?\s)))
    (pcase value
      ('t "true")
      (:false "false")
      (:null "null")
      ((pred stringp) (harness--json-string value))
      ((pred integerp) (number-to-string value))
      ((pred vectorp)
       (if (zerop (length value)) "[]"
         (concat "[\n"
                 (mapconcat (lambda (v) (concat pad (harness--json v (+ indent 2))))
                            value ",\n")
                 "\n" end "]")))
      (`(:object . ,pairs)
       (if (null pairs) "{}"
         (concat "{\n"
                 (mapconcat (lambda (p)
                              (concat pad (harness--json-string (car p)) ": "
                                      (harness--json (cdr p) (+ indent 2))))
                            pairs ",\n")
                 "\n" end "}")))
      (_ (error "Can't write %S as JSON" value)))))

(defun harness--case-files ()
  "Every regular file in the case directory, as (RELATIVE-PATH . CONTENTS)."
  (let (result)
    (dolist (f (directory-files-recursively harness--dir "" nil nil t))
      (when (file-regular-p f)
        (push (cons (file-relative-name f harness--dir)
                    (with-temp-buffer
                      (set-buffer-multibyte nil)
                      (insert-file-contents-literally f)
                      (decode-coding-string (buffer-string) 'utf-8-unix)))
              result)))
    (sort result (lambda (a b) (string< (car a) (car b))))))

(defun harness--state (&optional exited)
  "The `Expected' JSON object for the current state."
  (let* ((mini (active-minibuffer-window))
         (win (if mini (minibuffer-selected-window) (selected-window)))
         (buf (window-buffer win))
         (text (with-current-buffer buf
                 (save-restriction
                   (widen)
                   (buffer-substring-no-properties (point-min) (point-max)))))
         (point (window-point win))
         (mark (with-current-buffer buf (mark t)))
         (opt (lambda (v) (if v v :null)))
         (bool (lambda (v) (if v t :false))))
    `(:object
      ("buffer" . ,(harness--scrub (buffer-name buf)))
      ("text" . ,(harness--scrub text))
      ("point" . ,(harness--scrub-pos text point))
      ("mark" . ,(if mark (harness--scrub-pos text mark) :null))
      ("mark_active" . ,(funcall bool (buffer-local-value 'mark-active buf)))
      ("modified" . ,(funcall bool (buffer-modified-p buf)))
      ("kill_ring" . ,(vconcat (mapcar (lambda (s) (harness--scrub (substring-no-properties s)))
                                       kill-ring)))
      ("message" . ,(funcall opt (harness--scrub harness--message)))
      ("buffers" . ,(vconcat
                     (delq nil (mapcar (lambda (b)
                                         (let ((name (buffer-name b)))
                                           (unless (string-prefix-p " " name)
                                             (harness--scrub name))))
                                       (buffer-list)))))
      ("files" . (:object ,@(mapcar (lambda (f) (cons (car f) (harness--scrub (cdr f))))
                                    (harness--case-files))))
      ("minibuffer"
       . ,(if (not mini) :null
            (with-current-buffer (window-buffer mini)
              (let ((contents (minibuffer-contents-no-properties))
                    (pt (- (window-point mini) (minibuffer-prompt-end))))
                `(:object
                  ("prompt" . ,(harness--scrub (substring-no-properties
                                                (or (minibuffer-prompt) ""))))
                  ("contents" . ,(harness--scrub contents))
                  ("point" . ,(if (< pt 0) 1 (harness--scrub-pos contents (1+ pt)))))))))
      ,@(and exited '(("exited" . t))))))

(defun harness--write-result (&optional exited)
  (let ((json (concat (harness--json (harness--state exited) 0) "\n"))
        (tmp (concat harness--out-file ".tmp"))
        (harness--inhibit-capture t))
    (let ((coding-system-for-write 'utf-8-unix))
      (write-region json nil tmp nil 'silent))
    (rename-file tmp harness--out-file t)))

(defun harness--finish (&optional exited)
  "Write the result and exit, or fail if that goes wrong."
  (unless harness--finished
    (condition-case err
        (progn
          (harness--write-result exited)
          (setq harness--finished t)
          (harness--cleanup))
      (error (harness--fail "writing the result failed: %S" err)))
    (kill-emacs 0)))

(defun harness--post-command ()
  (condition-case err
      (when (and harness--started
                 (null unread-command-events)
                 (null executing-kbd-macro))
        (when prefix-arg
          (harness--fail "the keys end with a prefix argument and no command"))
        ;; The command loop deactivates the mark after this hook runs.
        (when (and mark-active deactivate-mark)
          (deactivate-mark))
        (harness--finish))
    (error (harness--fail "post-command-hook: %S" err))))

(defun harness--pre-command ()
  ;; Reading a key clears the echo area, and so does running the next
  ;; command of a keyboard macro.
  (unless harness--inhibit-capture
    (setq harness--message nil harness--echo nil harness--printing nil)))

(defun harness--kill-emacs-advice (orig &rest args)
  (if harness--finished
      (apply orig args)
    ;; A command exited Emacs (C-x C-c).
    (when unread-command-events
      (harness--fail "Emacs exited with keys left: %s"
                     (key-description (mapcar (lambda (e) (if (consp e) (cdr e) e))
                                              unread-command-events))))
    (harness--finish t)))

(defun harness--kill-emacs-hook ()
  (unless harness--finished
    (setq harness--finished t)
    (princ (format "harness: %s: Emacs exited before the keys were done\n"
                   harness--case-file)
           #'external-debugging-output)
    (harness--cleanup)
    (kill-emacs 3)))

(defun harness--stalled ()
  "Run when Emacs is idle, which only happens once the keys ran out."
  (unless harness--finished
    ;; The Lisp functions that were waiting, innermost first, without
    ;; this timer's own frames.
    (let ((waiting (cdr (memq 'timer-event-handler
                              (mapcar (lambda (f) (nth 1 f)) (backtrace-frames))))))
      (harness--fail
       "keys ran out while Emacs was waiting for input outside the command \
loop (an unfinished key sequence or an unanswered prompt), in: %s"
       (if waiting
           (mapconcat (lambda (f) (format "%S" f)) (seq-take waiting 8) " < ")
         "the command loop")))))

;;;; Setup

(defun harness--install ()
  ;; Advising primitives needs native-compiled trampolines.  Cache them
  ;; under /tmp rather than in ~/.emacs.d.
  (when (and (featurep 'native-compile) native-comp-enable-subr-trampolines)
    (setq native-comp-enable-subr-trampolines "/tmp/noel-oracle-trampolines/"))
  (advice-add 'message :around #'harness--message-advice)
  (advice-add 'minibuffer-message :around #'harness--minibuffer-message-advice)
  (advice-add 'current-message :override #'harness--current-message-advice)
  (advice-add 'write-region :after #'harness--write-region-advice)
  (advice-add 'start-kbd-macro :after #'harness--start-kbd-macro-advice)
  (dolist (f '(execute-kbd-macro call-last-kbd-macro end-kbd-macro start-kbd-macro))
    (advice-add f :around #'harness--run-macro-advice))
  (advice-add 'end-kbd-macro :before #'harness--end-kbd-macro-advice)
  (advice-add 'ding :override #'harness--ding-advice)
  (advice-add 'discard-input :around #'harness--discard-input-advice)
  (advice-add 'sit-for :around #'harness--sit-for-advice)
  (advice-add 'read-from-minibuffer :around #'harness--minibuffer-advice)
  (advice-add 'read-string :around #'harness--minibuffer-advice)
  (advice-add 'kill-emacs :around #'harness--kill-emacs-advice)
  (advice-add 'kill-buffer :around #'harness--kill-buffer-advice)
  (advice-add 'line-move-to-column :after #'harness--line-move-to-column-advice)
  (advice-add 'line-move-1 :around #'harness--line-move-1-advice)
  (advice-add 'pos-visible-in-window-p :around #'harness--pos-visible-advice)
  (setq line-move-visual nil)
  (add-hook 'minibuffer-setup-hook #'harness--minibuffer-setup -100)
  (add-hook 'pre-command-hook #'harness--pre-command -100)
  (add-hook 'post-command-hook #'harness--post-command 100)
  (add-hook 'kill-emacs-hook #'harness--kill-emacs-hook)
  (setq-default command-error-function #'harness--command-error)
  ;; `load' binds `standard-output', so set it once startup is done.
  (add-hook 'emacs-startup-hook
            (lambda () (setq standard-output #'harness--print-char)))
  (run-with-idle-timer 0.5 t #'harness--stalled)
  (when (get-buffer "*Native-compile-Log*")
    (kill-buffer "*Native-compile-Log*")))

(defun harness--main ()
  (let ((case-file (nth 0 command-line-args-left))
        (out-file (nth 1 command-line-args-left)))
    (setq command-line-args-left nil)
    (unless (and case-file out-file)
      (error "Usage: emacs -Q --batch -l harness.el CASE.case OUT.json"))
    (setq harness--case-file case-file
          harness--out-file (expand-file-name out-file))
    (unless (or (equal emacs-repository-version harness--emacs-revision)
                (getenv "NOEL_ORACLE_ANY_EMACS"))
      (error "The oracle needs Emacs %s, not %s"
             harness--emacs-revision emacs-repository-version))
    (let* ((case (harness--parse-case (harness--read-file case-file)))
           (files (plist-get case :files))
           (temporary-file-directory "/tmp/"))
      (setq harness--dir (directory-file-name
                          (file-truename (make-temp-file "noel-oracle-" t)))
            harness--state-dir (make-temp-file "noel-oracle-state-" t))
      (dolist (f files)
        (let ((path (expand-file-name (car f) harness--dir))
              (coding-system-for-write 'utf-8-unix))
          (make-directory (file-name-directory path) t)
          (write-region (cdr f) nil path nil 'silent)))
      (harness--apply-settings)
      ;; Lay the frame out like an 80x24 terminal: a 22-line window, its
      ;; mode line, and the echo area.
      (let ((f (selected-frame)))
        (set-frame-size f 80 (+ (frame-height f)
                                (- 23 (window-total-height (frame-root-window f))))))
      (setq default-directory (file-name-as-directory harness--dir)
            command-line-default-directory default-directory)
      (dolist (b (buffer-list))
        (with-current-buffer b (setq default-directory (file-name-as-directory harness--dir))))
      (with-current-buffer (get-buffer-create "*scratch*")
        (let ((inhibit-read-only t)) (erase-buffer))
        (text-mode)
        (setq buffer-undo-list nil)
        (set-buffer-modified-p nil))
      (switch-to-buffer "*scratch*")
      (when files
        (find-file (expand-file-name (car (car files)) harness--dir))
        (when-let* ((mode (plist-get case :mode)))
          (harness--enable-mode (intern mode)))
        (let ((point (plist-get case :point))
              (mark (plist-get case :mark)))
          (goto-char (if point (1+ point) (point-min)))
          (when mark
            (set-marker (mark-marker) (1+ mark)))
          (setq mark-active nil
                buffer-undo-list nil)))
      (with-current-buffer (messages-buffer)
        (let ((inhibit-read-only t)) (erase-buffer)))
      (harness--install)
      ;; (t . EVENT) marks each event as new input, not as one being
      ;; re-read, so it is recorded in `this-command-keys' and keyboard
      ;; macros like typed keys.
      (setq unread-command-events (mapcar (lambda (e) (cons t e))
                                          (harness--parse-keys (plist-get case :keys)))
            harness--message nil
            harness--echo nil
            harness--started t)
      ;; Let startup finish and enter the top-level command loop instead of
      ;; exiting.
      (setq noninteractive nil))))

(condition-case err
    (harness--main)
  (error
   (princ (format "harness: %s: %s\n" (or harness--case-file "?")
                  (error-message-string err))
          #'external-debugging-output)
   (harness--cleanup)
   (setq harness--finished t)
   (kill-emacs 2)))

;;; harness.el ends here
