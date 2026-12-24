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
;; fails with exit status 3 instead of hanging.  A pending query-replace
;; question is captured just before reading its next answer.

;;; Code:

(require 'subr-x)

;; The author's modes, and the grammars for Emacs's tree-sitter ones.
(load (expand-file-name "../author.el" (file-name-directory load-file-name)) nil t)

(defconst harness--emacs-revision
  (with-temp-buffer
    (insert-file-contents
     (expand-file-name "../../third_party/emacs-version.txt"
                       (file-name-directory (or load-file-name buffer-file-name))))
    (string-trim (buffer-string)))
  "The Emacs commit whose behavior the oracle records.")

(defvar harness--case-file nil "The case file being run.")
(defvar harness--out-file nil "Where to write the JSON result.")
(defvar harness--root nil "The private parent of the case directory.")
(defvar harness--dir nil "The case's temporary directory, without a final slash.")
(defvar harness--state-dir nil
  "A temporary directory for files Emacs keeps between sessions, such as
the list of known projects, so the case neither reads nor writes the
user's.")
(defvar harness--finished nil "Non-nil once the result is written or the case failed.")
(defvar harness--started nil "Non-nil once the keys are queued.")
(defvar harness--server nil
  "The eglot server of a case with a `--- server' section (design §27.12).")
(defvar harness--first-file nil "The absolute name of the case's first file.")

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
(defvar harness--serve-mode nil
  "Non-nil when running as a persistent worker reading cases on stdin.")
(defvar harness--dirty nil
  "Non-nil when the current case altered global state that requires a restart.")
(defvar harness--orig-cwd nil
  "The working directory when Emacs started.")

;;;; Failing

(defun harness--fail (fmt &rest args)
  "Report a failed case on stderr and exit with status 3."
  (unless harness--finished
    (setq harness--finished t)
    (princ (format "harness: %s: %s\n"
                   (or harness--case-file "?")
                   (apply #'format fmt args))
           #'external-debugging-output)
    (when harness--serve-mode
      (princ "\nNOEL_HARNESS_ERR\n" #'external-debugging-output))
    (harness--cleanup)
    (kill-emacs 3)))

(defun harness--cleanup (&optional keep-state)
  (when (and harness--root (file-directory-p harness--root)
             (not (getenv "NOEL_ORACLE_KEEP")))
    (ignore-errors (delete-directory harness--root t)))
  (setq harness--root nil harness--dir nil)
  (unless keep-state
    (when (and harness--state-dir (file-directory-p harness--state-dir))
      (ignore-errors (delete-directory harness--state-dir t)))
    (setq harness--state-dir nil)))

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
      ("server"
       (setf (plist-get harness--parse :server) ""
             (plist-get harness--parse :section) 'server))
      ("mode"
       (unless (string-match-p "\\`[a-z0-9+-]+-mode\\'" arg)
         (harness--parse-error lineno (format "bad mode %S" arg)))
       (setf (plist-get harness--parse :mode) arg
             (plist-get harness--parse :section) 'done))
      ("set"
       (unless (string-match-p "\\`[^ ]+ +[^ ]" arg)
         (harness--parse-error lineno (format "bad setting %S" arg)))
       (let ((sp (string-search " " arg)))
         (push (cons (substring arg 0 sp) (string-trim (substring arg sp)))
               (plist-get harness--parse :settings)))
       (setf (plist-get harness--parse :section) 'done))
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
                             :mode nil :settings nil :server nil))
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
            ('server
             (setf (plist-get harness--parse :server)
                   (concat (plist-get harness--parse :server) line)))
            ('done
             (unless (string-blank-p line)
               (harness--parse-error lineno "unexpected text"))))))))
  (list :description (plist-get harness--parse :description)
        :files (reverse (plist-get harness--parse :files))
        :point (plist-get harness--parse :point)
        :mark (plist-get harness--parse :mark)
        :mode (plist-get harness--parse :mode)
        :settings (reverse (plist-get harness--parse :settings))
        :server (plist-get harness--parse :server)
        :keys (string-join (reverse (plist-get harness--parse :keys)) " ")))

(defun harness--parse-keys (keys)
  "The events for KEYS, in `kbd' notation.
Each word is parsed on its own: given a whole sequence that starts with
\"C-x (\" and ends with \"C-x )\", `kbd' would drop those keys."
  (mapcan (lambda (word) (listify-key-sequence (kbd word)))
          (split-string keys)))

;;;; Language servers (design §27.12)

(defun harness--start-server (script)
  "Start the fake language server, playing SCRIPT, for the visited buffer,
as `M-x eglot' does, and wait until it has answered everything.
`NOEL_FAKE_LSP' names the server, built by `just oracle'."
  (let ((fake (or (getenv "NOEL_FAKE_LSP")
                  (error "A --- server case needs NOEL_FAKE_LSP")))
        (file (expand-file-name "script.json" harness--state-dir)))
    (let ((coding-system-for-write 'utf-8-unix))
      (write-region script nil file nil 'silent))
    (require 'eglot)
    ;; Batch Emacs has no input to cancel a request: waiting for some
    ;; would read the end of stdin, which exits.
    (advice-add 'jsonrpc-request :around #'harness--jsonrpc-request-advice)
    (setq eglot-server-programs `((,major-mode . (,fake ,file))))
    (let ((eglot-sync-connect t))
      (apply #'eglot (eglot--guess-contact)))
    (setq harness--server (eglot-current-server))
    (unless harness--server
      (error "The fake server didn't start"))
    (harness-wait)))

(defun harness--jsonrpc-request-advice (orig conn method params &rest args)
  (let ((args (copy-sequence args)))
    (when (plist-member args :cancel-on-input)
      (setq args (plist-put args :cancel-on-input nil)))
    (apply orig conn method params args)))

(defun harness-wait ()
  "The `<wait>' key: wait until the fake server has handled everything
sent to it before, so that what it sent back is handled too.  jsonrpc
holds the answers to other requests that arrive during the wait, and
runs them from timers once it is over, as an idle Emacs soon would:
this lets those timers run.  While requests are still unanswered
(eglot defers some), it waits again."
  (interactive)
  (when harness--server
    (let ((rounds 0))
      (while (progn
               (eglot--request harness--server :noel/barrier nil)
               (accept-process-output nil 0.05)
               (and (< (cl-incf rounds) 10)
                    (or (jsonrpc--continuations harness--server)
                        (> (hash-table-count
                            (jsonrpc--deferred-actions harness--server))
                           0))))))))

(defun harness--server-text (file)
  "The text the fake server holds for FILE, or nil without a server."
  (when (and harness--server (jsonrpc-running-p harness--server))
    (let* ((docs (eglot--request harness--server :noel/documents nil))
           (doc (plist-get docs (intern (concat ":" (eglot-path-to-uri file))))))
      (plist-get doc :text))))

;;;; Settings: `emacs -Q' (design §2.3)


(defun harness--apply-settings ()
  "Make `emacs -Q' deterministic for recording, as noel's defaults are
its (design §2.3). Nothing here is a preference."
  (set-language-environment "UTF-8")
  (prefer-coding-system 'utf-8)
  ;; Every buffer is in text mode, unless the case names a mode.
  (setq auto-mode-alist '(("" . text-mode))
        interpreter-mode-alist nil
        magic-mode-alist nil
        magic-fallback-mode-alist nil
        enable-local-variables nil
        enable-dir-local-variables nil
        ;; noel has no Lisp, so no lisp-interaction-mode *scratch*.
        initial-major-mode 'text-mode
        initial-scratch-message nil)
  ;; noel never writes backup or lock files (design §2.2).
  (setq make-backup-files nil
        create-lockfiles nil
        ;; Nothing written in ~/.emacs.d.
        auto-save-list-file-prefix nil
        inhibit-startup-message t
        inhibit-startup-screen t
        use-dialog-box nil
        ;; `compile-command''s default depends on the number of processors;
        ;; recordings are made as on a machine with 4, as noel's tests run.
        compile-command (format "make -k -j%d " (ceiling 4 1.5))
        user-emacs-directory-warning nil
        ;; No known projects, and none remembered in ~/.emacs.d.
        project-list-file (expand-file-name "projects" harness--state-dir)
        ;; No clipboard in batch.
        interprogram-cut-function nil
        interprogram-paste-function nil)
  ;; noel has no menu bar.
  (menu-bar-mode -1)
  ;; On in an interactive `emacs -Q', but not in batch.
  (transient-mark-mode 1)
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

(defun harness--read-key-advice (orig &rest args)
  ;; A pending query-replace question is an observable state, just
  ;; like an active minibuffer.  Capture it at the same boundary as
  ;; noel's input-closed hook, before reading the next answer.  This
  ;; worker cannot be reused halfway through a command.
  (when (and harness--started
             (null unread-command-events)
             (null executing-kbd-macro)
             (memq this-command '(query-replace query-replace-regexp)))
    (setq harness--dirty t)
    (when (car args)
      (setq harness--message (substring-no-properties (car args))))
    (harness--finish))
  ;; With a queue, read-key can consume a whole prefix binding for
  ;; a single query-replace answer.  Keep the rest of the binding
  ;; queued as if it had arrived after that single event.
  (let* ((keys unread-command-events)
         (key (apply orig args)))
    (when (and (memq this-command '(query-replace query-replace-regexp))
               (consp (car keys)) (eq (caar keys) t)
               (equal (cdar keys) key)
               (not (eq (cdr keys) unread-command-events)))
      (setq unread-command-events (cdr keys)))
    key))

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
  (if (or executing-kbd-macro noninteractive)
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
  "S with the case directory replaced by <dir>, and its name, which eglot
calls the project's, by <dir-name>."
  (if (and s harness--dir)
      (string-replace (file-name-nondirectory harness--dir) "<dir-name>"
                      (string-replace harness--dir "<dir>" s))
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
      ,@(and exited '(("exited" . t)))
      ,@(when-let* ((text (and harness--first-file
                               (harness--server-text harness--first-file))))
          `(("server_text" . ,(harness--scrub text)))))))

(defun harness--write-result (&optional exited)
  (let ((json (concat (harness--json (harness--state exited) 0) "\n"))
        (tmp (concat harness--out-file ".tmp"))
        (harness--inhibit-capture t))
    (let ((coding-system-for-write 'utf-8-unix))
      (write-region json nil tmp nil 'silent))
    (rename-file tmp harness--out-file t)))

(defun harness--finish (&optional exited)
  "Write the result and exit (or request the next case in `--serve' mode)."
  (unless harness--finished
    (condition-case err
        (progn
          (harness--write-result exited)
          (setq harness--finished t)
          (harness--cleanup (and harness--serve-mode
                                 (not exited)
                                 (not harness--dirty)
                                 (not defining-kbd-macro)
                                 (= (minibuffer-depth) 0))))
      (error (harness--fail "writing the result failed: %S" err)))
    (if (and harness--serve-mode
             (not exited)
             (not harness--dirty)
             (not defining-kbd-macro)
             (= (minibuffer-depth) 0))
        (progn
          (setq harness--started nil
                harness--finished nil
                harness--case-file nil
                harness--out-file nil
                harness--first-file nil
                unread-command-events (list 'harness-serve))
          (princ "\nNOEL_HARNESS_OK\n" #'external-debugging-output))
      (when harness--serve-mode
        (princ "\nNOEL_HARNESS_OK\n" #'external-debugging-output))
      (kill-emacs 0))))

(defvar-local harness--ranges-tick nil
  "The buffer's `buffer-chars-modified-tick' when its embedded parsers
last had their ranges brought up to date, or nil before the first time.")

(defun harness--pre-redisplay ()
  "Bring the embedded parsers' ranges up to date, as redisplay does.
A multi-language mode (mhtml-ts-mode) gives its JavaScript and CSS
parsers their ranges when the window is first fontified.  After a
change, `treesit--pre-redisplay' updates them where the primary
parser's tree changed, which a change inside a script's text needn't
be, and then the changed text is fontified again, which updates them
there (`treesit-font-lock-fontify-region'), as it does for the text
after the change once Emacs has been idle for `jit-lock-context-time'.
A batch Emacs never redisplays, so this runs where it would have: when
a case's file has been visited, and after each command."
  (with-demoted-errors "redisplay--pre-redisplay-functions: %S"
    (dolist (window (window-list nil t))
      (with-current-buffer (window-buffer window)
        (when (bound-and-true-p treesit-range-settings)
          (when harness--ranges-tick
            (treesit--pre-redisplay))
          (unless (eq harness--ranges-tick (buffer-chars-modified-tick))
            (treesit-update-ranges)
            (setq harness--ranges-tick (buffer-chars-modified-tick))))))))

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

(defvar harness--key-cleared nil
  "Non-nil once the key of the command about to run has cleared the
echo area.")

(defun harness--clear-echo ()
  ;; Reading a key clears the echo area, and so does running the next
  ;; command of a keyboard macro.
  (unless harness--inhibit-capture
    (setq harness--message nil harness--echo nil harness--printing nil)))

(defun harness--pre-command ()
  (if harness--key-cleared
      (setq harness--key-cleared nil)
    (harness--clear-echo)))

(defun harness--local-pre-command-advice (&rest _)
  "Clear the echo area before a buffer-local `pre-command-hook' function.
Interactively the key has cleared it before any of the hook runs, but
local functions run before the global ones, the harness's among them.
eldoc's reprints its last message, which must stay."
  (harness--clear-echo)
  (setq harness--key-cleared t))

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
  (when (and harness--started (not harness--finished))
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
  (advice-add 'eldoc-pre-command-refresh-echo-area :before
              #'harness--local-pre-command-advice)
  (advice-add 'minibuffer-message :around #'harness--minibuffer-message-advice)
  (advice-add 'current-message :override #'harness--current-message-advice)
  (advice-add 'write-region :after #'harness--write-region-advice)
  (advice-add 'start-kbd-macro :after #'harness--start-kbd-macro-advice)
  (dolist (f '(execute-kbd-macro call-last-kbd-macro end-kbd-macro start-kbd-macro))
    (advice-add f :around #'harness--run-macro-advice))
  (advice-add 'end-kbd-macro :before #'harness--end-kbd-macro-advice)
  (advice-add 'ding :override #'harness--ding-advice)
  (advice-add 'discard-input :around #'harness--discard-input-advice)
  (advice-add 'read-key :around #'harness--read-key-advice)
  (advice-add 'sit-for :around #'harness--sit-for-advice)
  (advice-add 'read-from-minibuffer :around #'harness--minibuffer-advice)
  (advice-add 'read-string :around #'harness--minibuffer-advice)
  ;; `yes-or-no-p' calls `read-from-minibuffer' from C, past the advice.
  (advice-add 'yes-or-no-p :around #'harness--minibuffer-advice)
  (advice-add 'kill-emacs :around #'harness--kill-emacs-advice)
  (advice-add 'kill-buffer :around #'harness--kill-buffer-advice)
  (advice-add 'line-move-to-column :after #'harness--line-move-to-column-advice)
  (advice-add 'line-move-1 :around #'harness--line-move-1-advice)
  (advice-add 'pos-visible-in-window-p :around #'harness--pos-visible-advice)
  (setq line-move-visual nil)
  (add-hook 'minibuffer-setup-hook #'harness--minibuffer-setup -100)
  (add-hook 'pre-command-hook #'harness--pre-command -100)
  (add-hook 'post-command-hook #'harness--pre-redisplay 90)
  (add-hook 'post-command-hook #'harness--post-command 100)
  (add-hook 'kill-emacs-hook #'harness--kill-emacs-hook)
  (setq-default command-error-function #'harness--command-error)
  ;; `load' binds `standard-output', so set it once startup is done.
  (add-hook 'emacs-startup-hook
            (lambda () (setq standard-output #'harness--print-char)))
  (run-with-idle-timer 0.5 t #'harness--stalled)
  (when (get-buffer "*Native-compile-Log*")
    (kill-buffer "*Native-compile-Log*")))

(defun harness--reset ()
  "Restore clean state between cases in `--serve' mode."
  (let ((harness--inhibit-capture t)
        (kill-buffer-query-functions nil))
    (delete-other-windows)
    (with-current-buffer (get-buffer-create "*scratch*")
      (let ((inhibit-read-only t)) (erase-buffer))
      (text-mode)
      (setq buffer-undo-list nil)
      (set-buffer-modified-p nil))
    (switch-to-buffer "*scratch*")
    (dolist (b (buffer-list))
      (let ((name (buffer-name b)))
        (unless (or (equal name "*scratch*")
                    (equal name "*Messages*")
                    (string-prefix-p " " name))
          (with-current-buffer b (set-buffer-modified-p nil))
          (ignore-errors (kill-buffer b)))))
    ;; A previous file with non-ASCII text can leave a copy in this
    ;; hidden buffer, where dabbrev can still find its words.
    (when-let* ((work (get-buffer " *code-conversion-work*")))
      (with-current-buffer work
        (let ((inhibit-read-only t)) (erase-buffer))))
    (setq kill-ring nil
          kill-ring-yank-pointer nil
          global-mark-ring nil
          register-alist nil
          search-ring nil
          regexp-search-ring nil
          minibuffer-history nil
          extended-command-history nil
          query-replace-history nil
          file-name-history nil
          buffer-name-history nil
          last-kbd-macro nil
          defining-kbd-macro nil
          executing-kbd-macro nil
          prefix-arg nil
          current-prefix-arg nil
          last-command nil
          real-last-command nil
          this-command nil
          harness--hidden-keys nil
          harness--key-cleared nil
          harness--dirty nil
          harness--server nil
          harness--first-file nil)
    (when (boundp 'isearch-string) (setq isearch-string ""))
    (when (boundp 'dabbrev--last-abbreviation)
      (setq dabbrev--last-abbreviation nil
            dabbrev--last-expansion nil
            dabbrev--last-table nil
            dabbrev--friend-buffer-list nil))
    (transient-mark-mode 1)
    (let ((f (selected-frame)))
      (set-frame-size f 80 (+ (frame-height f)
                              (- 23 (window-total-height (frame-root-window f))))))))

(defun harness--load-case (case-file out-file)
  "Load CASE-FILE into a fresh directory and queue its keys."
  (let ((abs-case (expand-file-name case-file harness--orig-cwd))
        (abs-out (expand-file-name out-file harness--orig-cwd)))
    (setq harness--case-file case-file
          harness--out-file abs-out
          harness--finished nil
          harness--dirty nil)
    (let* ((case (harness--parse-case (harness--read-file abs-case)))
         (files (plist-get case :files))
         (temporary-file-directory "/tmp/"))
    ;; Keep the basename in sync with run_case.  Dabbrev can insert
    ;; this name, and subsequent edits can leave just a fragment.
    (setq harness--root (file-truename (make-temp-file "tmp-" t))
          harness--dir (expand-file-name "noel-oracle-buffer" harness--root))
    (make-directory harness--dir)
    (dolist (f files)
      (let ((path (expand-file-name (car f) harness--dir))
            (coding-system-for-write 'utf-8-unix))
        (make-directory (file-name-directory path) t)
        (write-region (cdr f) nil path nil 'silent)))
    (when (or (plist-get case :settings) (plist-get case :server))
      (setq harness--dirty t))
    ;; The case's own settings, as an init file would set them.
    (dolist (s (plist-get case :settings))
      (author-set (car s) (cdr s)))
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
      (setq harness--first-file (expand-file-name (car (car files)) harness--dir))
      (find-file harness--first-file)
      (when-let* ((name (plist-get case :mode))
                  (mode (intern name)))
        (author-enable-mode mode)
        (unless (eq major-mode mode)
          (error "Requested %s but got %s" mode major-mode)))
      (harness--pre-redisplay)
      (let ((point (plist-get case :point))
            (mark (plist-get case :mark)))
        (goto-char (if point (1+ point) (point-min)))
        (when mark
          (set-marker (mark-marker) (1+ mark)))
        (setq mark-active nil
              buffer-undo-list nil))
      (when-let* ((script (plist-get case :server)))
        (harness--start-server script)
        (global-set-key [wait] #'harness-wait)))
    (with-current-buffer (messages-buffer)
      (let ((inhibit-read-only t)) (erase-buffer)))
    ;; (t . EVENT) marks each event as new input, not as one being
    ;; re-read, so it is recorded in `this-command-keys' and keyboard
    ;; macros like typed keys.
    (setq unread-command-events (mapcar (lambda (e) (cons t e))
                                        (harness--parse-keys (plist-get case :keys)))
          harness--message nil
          harness--echo nil
          harness--printing nil
          harness--key-cleared nil
          harness--started t)
    ;; A regexp match from parsing the keys can move the first SQL
    ;; statement boundary.  Start each case with fresh match data.
    (set-match-data nil))))

(defun harness--serve-next ()
  "Read the next `CASE\\tOUT' line from stdin and queue its keys."
  (interactive)
  (condition-case err
      (let ((line (condition-case nil
                      (let ((noninteractive t))
                        (read-from-minibuffer ""))
                    (end-of-file nil))))
        (if (or (null line) (string-empty-p line))
            (progn
              (setq harness--finished t)
              (harness--cleanup)
              (kill-emacs 0))
          (let* ((tab (string-search "\t" line))
                 (case-file (and tab (substring line 0 tab)))
                 (out-file (and tab (substring line (1+ tab)))))
            (unless (and case-file out-file)
              (harness--fail "bad serve request: %S" line))
            (let ((harness--inhibit-capture t))
              (harness--reset)
              (harness--load-case case-file out-file))
            ;; Make `last-command' nil for the case's first command.
            (setq this-command nil
                  last-command nil
                  real-last-command nil))))
    (error (harness--fail "serve: %s" (error-message-string err)))))

(defun harness--main ()
  (setq harness--orig-cwd default-directory)
  (unless (or (equal emacs-repository-version harness--emacs-revision)
              (getenv "NOEL_ORACLE_ANY_EMACS"))
    (error "The oracle needs Emacs %s, not %s"
           harness--emacs-revision emacs-repository-version))
  (let ((arg0 (nth 0 command-line-args-left))
        (arg1 (nth 1 command-line-args-left)))
    (setq command-line-args-left nil)
    (let ((temporary-file-directory "/tmp/"))
      (setq harness--state-dir (make-temp-file "noel-oracle-state-" t)))
    (harness--apply-settings)
    ;; Lay the frame out like an 80x24 terminal: a 22-line window, its
    ;; mode line, and the echo area.
    (let ((f (selected-frame)))
      (set-frame-size f 80 (+ (frame-height f)
                              (- 23 (window-total-height (frame-root-window f))))))
    (if (equal arg0 "--serve")
        (progn
          (setq harness--serve-mode t)
          (global-set-key [harness-serve] #'harness--serve-next)
          (harness--install)
          (setq unread-command-events (list 'harness-serve))
          (setq noninteractive nil))
      (unless (and arg0 arg1)
        (error "Usage: emacs -Q --batch -l harness.el CASE.case OUT.json"))
      (harness--load-case arg0 arg1)
      (harness--install)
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
