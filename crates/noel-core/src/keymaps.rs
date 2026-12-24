//! The built-in keymaps (design §10.3), with the oracle Emacs's default
//! bindings for the commands noel has. Comments name where Emacs defines
//! each group.

use crate::buffer::{BufferId, Mode};
use crate::command::Commands;
use crate::editor::Editor;
use crate::key::{Key, KeyCode};
use crate::keymap::{Binding, KeymapId, Keymaps};

/// Builds every built-in keymap and returns the global map.
pub fn build(km: &mut Keymaps, cmds: &Commands) -> KeymapId {
    let global = km.create("global-map", None);
    let bind = |km: &mut Keymaps, map: KeymapId, keys: &str, cmd: &str| {
        km.bind(map, keys, cmds.id(cmd));
    };
    km.get_mut(global).default = Some(cmds.id("self-insert-command"));

    // Control keys (src/keymap.c, lisp/bindings.el, lisp/simple.el).
    for (k, c) in [
        ("C-@", "set-mark-command"),
        ("C-SPC", "set-mark-command"),
        ("C-a", "move-beginning-of-line"),
        ("C-b", "backward-char"),
        ("C-d", "delete-char"),
        ("C-e", "move-end-of-line"),
        ("C-f", "forward-char"),
        ("C-g", "keyboard-quit"),
        ("TAB", "indent-for-tab-command"),
        ("C-j", "electric-newline-and-maybe-indent"),
        ("C-k", "kill-line"),
        ("C-l", "recenter-top-bottom"),
        ("RET", "newline"),
        ("C-n", "next-line"),
        ("C-o", "open-line"),
        ("C-p", "previous-line"),
        ("C-q", "quoted-insert"),
        ("C-t", "transpose-chars"),
        ("C-u", "universal-argument"),
        ("C-v", "scroll-up-command"),
        ("C-w", "kill-region"),
        ("C-y", "yank"),
        ("C-z", "suspend-frame"),
        ("C-_", "undo"),
        ("C-/", "undo"),
        ("C-?", "undo-redo"),
        ("C-M-_", "undo-redo"),
        ("DEL", "delete-backward-char"),
        ("C--", "negative-argument"),
        ("C-M-o", "split-line"),
        ("C-M-w", "append-next-kill"),
        ("C-M-v", "scroll-other-window"),
        ("C-M-S-v", "scroll-other-window-down"),
        ("C-M-l", "reposition-window"),
    ] {
        bind(km, global, k, c);
    }
    for d in 0..=9 {
        bind(km, global, &format!("C-{d}"), "digit-argument");
        bind(km, global, &format!("M-{d}"), "digit-argument");
        bind(km, global, &format!("C-M-{d}"), "digit-argument");
    }
    // Meta keys (lisp/bindings.el, lisp/simple.el, lisp/paragraphs.el).
    for (k, c) in [
        ("M-x", "execute-extended-command"),
        ("M-f", "forward-word"),
        ("M-b", "backward-word"),
        ("C-M-c", "exit-recursive-edit"),
        ("M-k", "kill-sentence"),
        ("M-d", "kill-word"),
        ("M-DEL", "backward-kill-word"),
        ("M-a", "backward-sentence"),
        ("M-e", "forward-sentence"),
        ("M-{", "backward-paragraph"),
        ("M-}", "forward-paragraph"),
        ("M-<", "beginning-of-buffer"),
        ("M->", "end-of-buffer"),
        ("M-m", "back-to-indentation"),
        ("M-u", "upcase-word"),
        ("M-l", "downcase-word"),
        ("M-c", "capitalize-word"),
        ("M-t", "transpose-words"),
        ("M-w", "kill-ring-save"),
        ("M-y", "yank-pop"),
        ("M-z", "zap-to-char"),
        ("M-v", "scroll-down-command"),
        ("M-r", "move-to-window-line-top-bottom"),
        ("M-\\", "delete-horizontal-space"),
        ("M-SPC", "cycle-spacing"),
        ("M-^", "delete-indentation"),
        ("M-=", "count-words-region"),
        ("M-@", "mark-word"),
        ("M-h", "mark-paragraph"),
        ("M-i", "tab-to-tab-stop"),
        ("M-q", "fill-paragraph"),
        ("M--", "negative-argument"),
        ("C-M--", "negative-argument"),
        ("M-ESC ESC", "keyboard-escape-quit"),
        ("M-g g", "goto-line"),
        ("M-g M-g", "goto-line"),
        ("M-g c", "goto-char"),
        ("M-g i", "imenu"),
        ("M-g TAB", "move-to-column"),
    ] {
        bind(km, global, k, c);
    }
    // Function keys (lisp/bindings.el).
    for (k, c) in [
        ("<up>", "previous-line"),
        ("<down>", "next-line"),
        ("<left>", "left-char"),
        ("<right>", "right-char"),
        ("C-<left>", "left-word"),
        ("C-<right>", "right-word"),
        ("M-<left>", "left-word"),
        ("M-<right>", "right-word"),
        ("C-<up>", "backward-paragraph"),
        ("C-<down>", "forward-paragraph"),
        ("<home>", "move-beginning-of-line"),
        ("<end>", "move-end-of-line"),
        ("C-<home>", "beginning-of-buffer"),
        ("C-<end>", "end-of-buffer"),
        ("M-<home>", "beginning-of-buffer-other-window"),
        ("M-<end>", "end-of-buffer-other-window"),
        ("<prior>", "scroll-down-command"),
        ("<next>", "scroll-up-command"),
        ("C-M-<next>", "scroll-other-window"),
        ("C-M-<prior>", "scroll-other-window-down"),
        ("<insert>", "overwrite-mode"),
        ("<deletechar>", "delete-forward-char"),
        ("C-<deletechar>", "kill-word"),
        ("M-<deletechar>", "kill-word"),
        ("C-DEL", "backward-kill-word"),
        ("C-S-DEL", "kill-whole-line"),
        ("<f3>", "kmacro-start-macro-or-insert-counter"),
        ("<f4>", "kmacro-end-or-call-macro"),
    ] {
        bind(km, global, k, c);
    }
    // C-x (lisp/bindings.el, lisp/files.el, lisp/window.el, lisp/simple.el,
    // lisp/progmodes/project.el).
    for (k, c) in [
        ("C-x C-f", "find-file"),
        ("C-x C-r", "find-file-read-only"),
        ("C-x C-v", "find-alternate-file"),
        ("C-x C-s", "save-buffer"),
        ("C-x C-w", "write-file"),
        ("C-x s", "save-some-buffers"),
        ("C-x i", "insert-file"),
        ("C-x C-q", "read-only-mode"),
        ("C-x b", "switch-to-buffer"),
        ("C-x k", "kill-buffer"),
        ("C-x C-b", "list-buffers"),
        ("C-x <left>", "previous-buffer"),
        ("C-x <right>", "next-buffer"),
        ("C-x C-<left>", "previous-buffer"),
        ("C-x C-<right>", "next-buffer"),
        ("C-x 2", "split-window-below"),
        ("C-x 3", "split-window-right"),
        ("C-x o", "other-window"),
        ("C-x 0", "delete-window"),
        ("C-x 1", "delete-other-windows"),
        ("C-x ^", "enlarge-window"),
        ("C-x }", "enlarge-window-horizontally"),
        ("C-x {", "shrink-window-horizontally"),
        ("C-x -", "shrink-window-if-larger-than-buffer"),
        ("C-x +", "balance-windows"),
        ("C-x 4 f", "find-file-other-window"),
        ("C-x 4 r", "find-file-read-only-other-window"),
        ("C-x 4 C-f", "find-file-other-window"),
        ("C-x 4 b", "switch-to-buffer-other-window"),
        ("C-x 4 0", "kill-buffer-and-window"),
        ("C-x x g", "revert-buffer-quick"),
        ("C-x x r", "rename-buffer"),
        ("C-x x u", "rename-uniquely"),
        ("C-x x i", "insert-buffer"),
        ("C-x x t", "toggle-truncate-lines"),
        ("C-x C-d", "list-directory"),
        ("C-x C-j", "dired-jump"),
        ("C-x d", "dired"),
        ("C-x 4 d", "dired-other-window"),
        ("C-x p d", "project-find-dir"),
        ("C-x p f", "project-find-file"),
        ("C-x p g", "project-find-regexp"),
        ("C-x p c", "project-compile"),
        ("C-x p x", "project-execute-extended-command"),
        ("C-x p p", "project-switch-project"),
        ("C-x p o", "project-any-command"),
        ("C-x p r", "project-query-replace-regexp"),
        ("C-x p !", "project-shell-command"),
        ("C-x p &", "project-async-shell-command"),
        ("C-x p b", "project-switch-to-buffer"),
        ("C-x p k", "project-kill-buffers"),
        ("C-x C-c", "save-buffers-kill-terminal"),
        ("C-x C-z", "suspend-frame"),
        ("C-x u", "undo"),
        ("C-x z", "repeat"),
        ("C-x (", "kmacro-start-macro"),
        ("C-x )", "kmacro-end-macro"),
        ("C-x e", "kmacro-end-and-call-macro"),
        ("C-x C-k r", "apply-macro-to-region-lines"),
        ("C-x C-k C-c", "kmacro-set-counter"),
        ("C-x C-k C-i", "kmacro-insert-counter"),
        ("C-x C-k n", "kmacro-name-last-macro"),
        ("C-x DEL", "backward-kill-sentence"),
        ("C-x C-SPC", "pop-global-mark"),
        ("C-x C-@", "pop-global-mark"),
        ("C-x C-n", "set-goal-column"),
        ("C-x q", "kbd-macro-query"),
        ("C-x C-x", "exchange-point-and-mark"),
        ("C-x SPC", "rectangle-mark-mode"),
        ("C-x r SPC", "point-to-register"),
        ("C-x r C-SPC", "point-to-register"),
        ("C-x r C-@", "point-to-register"),
        ("C-x r j", "jump-to-register"),
        ("C-x r B", "buffer-to-register"),
        ("C-x r F", "file-to-register"),
        ("C-x r f", "frameset-to-register"),
        ("C-x r w", "window-configuration-to-register"),
        ("C-x r s", "copy-to-register"),
        ("C-x r x", "copy-to-register"),
        ("C-x r r", "copy-rectangle-to-register"),
        ("C-x r i", "insert-register"),
        ("C-x r g", "insert-register"),
        ("C-x r +", "increment-register"),
        ("C-x r n", "number-to-register"),
        ("C-x r k", "kill-rectangle"),
        ("C-x r M-w", "copy-rectangle-as-kill"),
        ("C-x r d", "delete-rectangle"),
        ("C-x r y", "yank-rectangle"),
        ("C-x r c", "clear-rectangle"),
        ("C-x r o", "open-rectangle"),
        ("C-x r t", "string-rectangle"),
        ("C-x r N", "rectangle-number-lines"),
        ("C-x h", "mark-whole-buffer"),
        ("C-x n n", "narrow-to-region"),
        ("C-x n w", "widen"),
        ("C-x n d", "narrow-to-defun"),
        ("C-x n p", "narrow-to-page"),
        ("C-x [", "backward-page"),
        ("C-x ]", "forward-page"),
        ("C-x C-p", "mark-page"),
        ("C-x l", "count-lines-page"),
        ("C-x C-u", "upcase-region"),
        ("C-x C-l", "downcase-region"),
        ("C-x C-t", "transpose-lines"),
        ("C-x C-o", "delete-blank-lines"),
        ("C-x TAB", "indent-rigidly"),
        ("C-M-\\", "indent-region"),
        ("M-g n", "next-error"),
        ("M-g M-n", "next-error"),
        // lisp/progmodes/xref.el's autoloaded keys.
        ("M-.", "xref-find-definitions"),
        ("M-,", "xref-go-back"),
        ("C-M-,", "xref-go-forward"),
        ("M-?", "xref-find-references"),
        ("C-M-.", "xref-find-apropos"),
        ("M-g .", "xref-find-by-kind"),
        ("M-g M-.", "xref-find-by-kind"),
        ("C-x 4 .", "xref-find-definitions-other-window"),
        // lisp/bindings.el: `(define-key esc-map "\t" 'complete-symbol)'.
        ("C-M-i", "complete-symbol"),
        ("C-x `", "next-error"),
        ("M-g p", "previous-error"),
        ("M-g M-p", "previous-error"),
        ("C-x =", "what-cursor-position"),
        ("C-x f", "set-fill-column"),
        ("M-~", "not-modified"),
    ] {
        bind(km, global, k, c);
    }
    // C-h (lisp/help.el).
    for (k, c) in [
        ("C-h a", "apropos-command"),
        ("C-h k", "describe-key"),
        ("C-h c", "describe-key-briefly"),
        ("C-h f", "describe-function"),
        ("C-h v", "describe-variable"),
        ("C-h b", "describe-bindings"),
        ("C-h w", "where-is"),
        ("C-h m", "describe-mode"),
        ("C-h e", "view-echo-area-messages"),
        ("C-h l", "view-lossage"),
        ("C-h x", "describe-command"),
        ("C-h o", "describe-symbol"),
        ("C-h C-h", "help-for-help"),
        ("C-h .", "display-local-help"),
        ("C-h ?", "help-for-help"),
        ("<f1> a", "apropos-command"),
        ("<f1> k", "describe-key"),
        ("<f1> c", "describe-key-briefly"),
        ("<f1> f", "describe-function"),
        ("<f1> v", "describe-variable"),
        ("<f1> b", "describe-bindings"),
        ("<f1> w", "where-is"),
        ("<f1> m", "describe-mode"),
        ("<f1> e", "view-echo-area-messages"),
    ] {
        bind(km, global, k, c);
    }

    // Prefix keys Emacs defines whose commands noel doesn't have yet, so
    // that typing them reads a whole sequence ("C-c C-c is undefined").
    for p in [
        "C-c",
        "C-x a",
        "C-x 5",
        "C-x 6",
        "C-x 8",
        "C-x v",
        "C-x t",
        "C-x x",
        "C-x C-k",
        "C-x RET",
        "C-x @",
        "C-x ESC",
        "M-s",
        "C-x 4 C-o",
    ] {
        let seq = crate::key::parse_keys(p).unwrap();
        let name = format!("{p} prefix");
        let m = km.create(&name, None);
        let mut cur = global;
        for (i, k) in seq.iter().enumerate() {
            if i + 1 == seq.len() {
                km.get_mut(cur)
                    .map
                    .entry(*k)
                    .or_insert(crate::keymap::Binding::Prefix(m));
            } else if let Some(crate::keymap::Binding::Prefix(next)) =
                km.get(cur).map.get(k).copied()
            {
                cur = next;
            }
        }
    }

    bind(km, global, "M-s o", "occur");
    bind(km, global, "M-s .", "isearch-forward-symbol-at-point");
    bind(km, global, "M-s w", "isearch-forward-word");
    bind(km, global, "M-s _", "isearch-forward-symbol");
    bind(km, global, "M-s h r", "highlight-regexp");
    bind(km, global, "M-s h .", "highlight-symbol-at-point");
    bind(km, global, "M-s h u", "unhighlight-regexp");

    // Minibuffer maps (src/minibuf.c, lisp/bindings.el, lisp/minibuffer.el).
    let mini = km.create("minibuffer-local-map", None);
    for (k, c) in [
        ("RET", "exit-minibuffer"),
        ("C-j", "exit-minibuffer"),
        ("C-g", "abort-minibuffers"),
        ("M-n", "next-history-element"),
        ("<next>", "next-history-element"),
        ("<down>", "next-history-element"),
        ("M-p", "previous-history-element"),
        ("<prior>", "previous-history-element"),
        ("<up>", "previous-history-element"),
        ("TAB", "self-insert-command"),
    ] {
        bind(km, mini, k, c);
    }
    let completion = km.create("minibuffer-local-completion-map", Some(mini));
    for (k, c) in [
        ("TAB", "minibuffer-complete"),
        ("S-TAB", "minibuffer-complete"),
        ("SPC", "minibuffer-complete-word"),
        ("RET", "minibuffer-completion-exit"),
        ("?", "minibuffer-completion-help"),
        ("<prior>", "switch-to-completions"),
        ("M-v", "switch-to-completions"),
        ("M-<up>", "minibuffer-previous-completion"),
        ("M-<down>", "minibuffer-next-completion"),
        ("M-RET", "minibuffer-choose-completion"),
    ] {
        bind(km, completion, k, c);
    }
    let must = km.create("minibuffer-local-must-match-map", Some(completion));
    bind(km, must, "RET", "minibuffer-complete-and-exit");
    bind(km, must, "C-j", "minibuffer-complete-and-exit");
    let filename = km.create("minibuffer-local-filename-completion-map", Some(completion));
    bind(km, filename, "SPC", "self-insert-command");
    bind(km, filename, "RET", "minibuffer-complete-and-exit");
    bind(km, filename, "C-j", "minibuffer-complete-and-exit");
    let filename_must = km.create("minibuffer-local-filename-must-match-map", Some(filename));
    bind(km, filename_must, "RET", "minibuffer-complete-and-exit");
    // `minibuffer-complete-and-exit` with `confirm-after-completion` in
    // the non-must-match file map is handled by the completer's Require.
    // Reading shell commands (lisp/simple.el).
    let shell = km.create("minibuffer-local-shell-command-map", Some(mini));
    bind(km, shell, "TAB", "completion-at-point");

    // Editing the isearch string in the minibuffer (lisp/isearch.el).
    let isearch_mini = km.create("minibuffer-local-isearch-map", Some(mini));
    bind(km, isearch_mini, "C-s", "isearch-forward-exit-minibuffer");
    bind(km, isearch_mini, "C-r", "isearch-reverse-exit-minibuffer");

    // read-multiple-choice's short form (lisp/emacs-lisp/rmc.el): a key
    // answers, or is wrong; ? lists the choices.
    let rmc = km.create("read-multiple-choice-map", Some(mini));
    km.get_mut(rmc).default = Some(cmds.id("rmc-char"));
    bind(km, rmc, "?", "rmc-help");

    // y-or-n-p (lisp/subr.el, with query-replace-map's answers).
    let yn = km.create("y-or-n-p-map", Some(mini));
    for k in ["y", "Y", "SPC", ",", ".", "!"] {
        bind(km, yn, k, "y-or-n-p-insert-y");
    }
    for k in ["n", "N", "DEL", "<deletechar>"] {
        bind(km, yn, k, "y-or-n-p-insert-n");
    }
    for k in ["q", "RET", "e", "E", "^", "u", "U", "C-r", "C-w"] {
        bind(km, yn, k, "y-or-n-p-insert-other");
    }
    for k in ["C-g", "C-]", "ESC"] {
        bind(km, yn, k, "abort-recursive-edit");
    }
    // `help-char` shows the question's `help-form`, if it has one.
    bind(km, yn, "C-h", "help-form-show");
    km.get_mut(yn).default = Some(cmds.id("y-or-n-p-insert-other"));

    // map-y-or-n-p (lisp/emacs-lisp/map-ynp.el) as `save-some-buffers`
    // asks with it, in the minibuffer: its answer keys, query-replace-map's
    // and the action keys, end the reading; other insertable characters
    // say how to get help; the rest are the minibuffer's own. `<escape>`
    // is left out, as noel can't tell it from the `ESC` of a Meta key.
    let ynp = km.create("map-y-or-n-p-map", Some(mini));
    for k in [
        "y",
        "Y",
        "SPC",
        "n",
        "N",
        "DEL",
        "<backspace>",
        "<deletechar>",
        "!",
        ".",
        ",",
        "q",
        "RET",
        "^",
        "u",
        "U",
        "e",
        "E",
        "C-w",
        "C-g",
        "C-]",
        "C-h",
        "?",
        "<f1>",
        "C-l",
        "C-v",
        "<next>",
        "M-v",
        "<prior>",
        "C-M-v",
        "M-<next>",
        "C-M-S-v",
        "M-<prior>",
        "M-~",
        "C-r",
        "C-f",
        "d",
    ] {
        bind(km, ynp, k, "map-y-or-n-p-answer");
    }
    km.get_mut(ynp).default = Some(cmds.id("map-y-or-n-p-help"));

    // isearch (lisp/isearch.el `isearch-mode-map`): printing characters
    // add to the string; keys it doesn't bind end the search.
    for (k, c) in [
        ("C-s", "isearch-forward"),
        ("C-r", "isearch-backward"),
        ("C-M-s", "isearch-forward-regexp"),
        ("C-M-r", "isearch-backward-regexp"),
        ("M-%", "query-replace"),
        ("C-M-%", "query-replace-regexp"),
        // lisp/newcomment.el, lisp/bindings.el.
        ("M-;", "comment-dwim"),
        ("C-x C-;", "comment-line"),
        ("M-j", "default-indent-new-line"),
        ("C-M-j", "default-indent-new-line"),
        // lisp/emacs-lisp/lisp.el, lisp/bindings.el.
        ("C-M-f", "forward-sexp"),
        ("C-M-<right>", "forward-sexp"),
        ("C-M-b", "backward-sexp"),
        ("C-M-<left>", "backward-sexp"),
        ("C-M-k", "kill-sexp"),
        ("C-M-DEL", "backward-kill-sexp"),
        ("C-M-<backspace>", "backward-kill-sexp"),
        ("C-M-SPC", "mark-sexp"),
        ("C-M-@", "mark-sexp"),
        ("C-M-t", "transpose-sexps"),
        ("C-M-n", "forward-list"),
        ("C-M-p", "backward-list"),
        ("C-M-u", "backward-up-list"),
        ("C-M-<up>", "backward-up-list"),
        ("C-M-d", "down-list"),
        ("C-M-<down>", "down-list"),
        ("C-M-a", "beginning-of-defun"),
        ("C-M-<home>", "beginning-of-defun"),
        ("C-M-e", "end-of-defun"),
        ("C-M-<end>", "end-of-defun"),
        ("C-M-h", "mark-defun"),
        // lisp/dabbrev.el.
        ("M-/", "dabbrev-expand"),
        // lisp/bindings.el.
        ("M-!", "shell-command"),
        ("M-|", "shell-command-on-region"),
        ("M-&", "async-shell-command"),
    ] {
        bind(km, global, k, c);
    }
    let isearch = km.create("isearch-mode-map", None);
    km.get_mut(isearch).default = Some(cmds.id("isearch-printing-char"));
    for (k, c) in [
        ("TAB", "isearch-printing-char"),
        ("C-j", "isearch-printing-char"),
        ("C-s", "isearch-repeat-forward"),
        ("C-M-s", "isearch-repeat-forward"),
        ("C-r", "isearch-repeat-backward"),
        ("C-M-r", "isearch-repeat-backward"),
        ("DEL", "isearch-delete-char"),
        ("C-M-d", "isearch-del-char"),
        ("C-g", "isearch-abort"),
        ("M-ESC ESC", "isearch-cancel"),
        ("RET", "isearch-exit"),
        ("C-q", "isearch-quote-char"),
        ("C-w", "isearch-yank-word-or-char"),
        ("C-M-w", "isearch-yank-symbol-or-char"),
        ("C-M-y", "isearch-yank-char"),
        ("C-y", "isearch-yank-kill"),
        ("M-y", "isearch-yank-pop-only"),
        ("M-e", "isearch-edit-string"),
        ("M-s e", "isearch-edit-string"),
        ("M-c", "isearch-toggle-case-fold"),
        ("M-s c", "isearch-toggle-case-fold"),
        ("M-r", "isearch-toggle-regexp"),
        ("M-s r", "isearch-toggle-regexp"),
        ("M-s w", "isearch-toggle-word"),
        ("M-s _", "isearch-toggle-symbol"),
        ("M-n", "isearch-ring-advance"),
        ("M-p", "isearch-ring-retreat"),
        ("M-%", "isearch-query-replace"),
        ("C-M-%", "isearch-query-replace-regexp"),
    ] {
        bind(km, isearch, k, c);
    }

    // Transient maps.
    let uarg = km.create("universal-argument-map", None);
    for d in 0..=9 {
        bind(km, uarg, &d.to_string(), "digit-argument");
    }
    bind(km, uarg, "-", "universal-argument-minus");
    bind(km, uarg, "C-u", "universal-argument-more");
    let repeat = km.create("repeat-map", None);
    bind(km, repeat, "z", "repeat");
    km.create("kmacro-repeat-map", None);
    let rigid = km.create("indent-rigidly-map", None);
    bind(km, rigid, "<left>", "indent-rigidly-left");
    bind(km, rigid, "<right>", "indent-rigidly-right");
    bind(km, rigid, "S-<left>", "indent-rigidly-left-to-tab-stop");
    bind(km, rigid, "S-<right>", "indent-rigidly-right-to-tab-stop");

    // Special modes (lisp/simple.el `special-mode-map`, help-mode.el,
    // buff-menu.el, simple.el `completion-list-mode-map`).
    let special = km.create("special-mode-map", None);
    // Special buffers suppress self-insertion while leaving explicit
    // bindings, including those of derived modes, available.
    km.get_mut(special).default = Some(cmds.id("undefined"));
    let special_keys = [
        ("q", "quit-window"),
        ("SPC", "scroll-up-command"),
        ("S-SPC", "scroll-down-command"),
        ("DEL", "scroll-down-command"),
        ("?", "describe-mode"),
        ("h", "describe-mode"),
        (">", "end-of-buffer"),
        ("<", "beginning-of-buffer"),
        ("-", "negative-argument"),
        ("g", "revert-buffer"),
    ];
    for (k, c) in special_keys {
        bind(km, special, k, c);
    }
    for d in 0..=9 {
        bind(km, special, &d.to_string(), "digit-argument");
    }
    let dired = km.create("dired-mode-map", Some(special));
    for (k, c) in [
        ("n", "dired-next-line"),
        ("SPC", "dired-next-line"),
        ("C-n", "dired-next-line"),
        ("<down>", "dired-next-line"),
        ("p", "dired-previous-line"),
        ("C-p", "dired-previous-line"),
        ("<up>", "dired-previous-line"),
        ("f", "dired-find-file"),
        ("e", "dired-find-file"),
        ("RET", "dired-find-file"),
        ("o", "dired-find-file-other-window"),
        ("C-o", "dired-display-file"),
        ("a", "dired-find-alternate-file"),
        ("v", "dired-view-file"),
        ("A", "dired-do-find-regexp"),
        ("Q", "dired-do-find-regexp-and-replace"),
        ("* ?", "dired-unmark-all-files"),
        ("M-DEL", "dired-unmark-all-files"),
        ("^", "dired-up-directory"),
        ("j", "dired-goto-file"),
        ("l", "dired-do-redisplay"),
        ("s", "dired-sort-toggle-or-edit"),
        ("(", "dired-hide-details-mode"),
        ("m", "dired-mark"),
        ("* m", "dired-mark"),
        ("d", "dired-flag-file-deletion"),
        ("u", "dired-unmark"),
        ("* u", "dired-unmark"),
        ("DEL", "dired-unmark-backward"),
        ("U", "dired-unmark-all-marks"),
        ("* !", "dired-unmark-all-marks"),
        ("t", "dired-toggle-marks"),
        ("* t", "dired-toggle-marks"),
        ("* /", "dired-mark-directories"),
        ("* @", "dired-mark-symlinks"),
        ("* *", "dired-mark-executables"),
        ("* %", "dired-mark-files-regexp"),
        ("% m", "dired-mark-files-regexp"),
        ("% d", "dired-flag-files-regexp"),
        ("~", "dired-flag-backup-files"),
        ("#", "dired-flag-auto-save-files"),
        ("* N", "dired-number-of-marked-files"),
        ("M-{", "dired-prev-marked-file"),
        ("M-}", "dired-next-marked-file"),
        ("k", "dired-do-kill-lines"),
        ("w", "dired-copy-filename-as-kill"),
        ("+", "dired-create-directory"),
        ("C", "dired-do-copy"),
        ("R", "dired-do-rename"),
        ("H", "dired-do-hardlink"),
        ("S", "dired-do-symlink"),
        ("Y", "dired-do-relsymlink"),
        ("D", "dired-do-delete"),
        ("x", "dired-do-flagged-delete"),
        ("M", "dired-do-chmod"),
        ("?", "dired-summary"),
    ] {
        bind(km, dired, k, c);
    }
    let view = km.create("view-mode-map", None);
    for d in 0..=9 {
        bind(km, view, &d.to_string(), "digit-argument");
    }
    bind(km, view, "-", "negative-argument");
    for (k, c) in [
        ("q", "View-quit"),
        ("Q", "View-quit-all"),
        ("e", "View-exit"),
        ("E", "View-exit-and-edit"),
        ("SPC", "scroll-up-command"),
        ("DEL", "scroll-down-command"),
        ("RET", "View-scroll-line-forward"),
        ("s", "isearch-forward"),
        ("r", "isearch-backward"),
        ("/", "isearch-forward-regexp"),
        ("\\", "isearch-backward-regexp"),
        ("<", "beginning-of-buffer"),
        (">", "end-of-buffer"),
        ("g", "goto-line"),
    ] {
        bind(km, view, k, c);
    }
    km.create("help-mode-map", Some(special));
    // There's nothing to revert *Messages* from.
    let messages = km.create("messages-buffer-mode-map", Some(special));
    bind(km, messages, "g", "undefined");
    let menu = km.create("Buffer-menu-mode-map", Some(special));
    for (k, c) in [
        ("v", "Buffer-menu-this-window"),
        ("1", "Buffer-menu-1-window"),
        ("f", "Buffer-menu-this-window"),
        ("e", "Buffer-menu-this-window"),
        ("RET", "Buffer-menu-this-window"),
        ("o", "Buffer-menu-other-window"),
        ("C-o", "Buffer-menu-switch-other-window"),
        ("s", "Buffer-menu-save"),
        ("d", "Buffer-menu-delete"),
        ("k", "Buffer-menu-delete"),
        ("C-k", "Buffer-menu-delete"),
        ("C-d", "Buffer-menu-delete-backwards"),
        ("x", "Buffer-menu-execute"),
        ("SPC", "next-line"),
        ("n", "next-line"),
        ("p", "previous-line"),
        ("DEL", "Buffer-menu-backup-unmark"),
        ("~", "Buffer-menu-not-modified"),
        ("u", "Buffer-menu-unmark"),
        ("%", "Buffer-menu-toggle-read-only"),
        ("g", "Buffer-menu-revert"),
    ] {
        bind(km, menu, k, c);
    }
    // Programming modes (lisp/progmodes/prog-mode.el).
    let prog = km.create("prog-mode-map", None);
    bind(km, prog, "M-q", "prog-fill-reindent-defun");
    let make = km.create("makefile-gmake-mode-map", Some(prog));
    bind(km, make, "M-q", "fill-paragraph");
    let sql = km.create("sql-mode-map", Some(prog));
    km.get_mut(sql).remaps.extend([
        (
            cmds.id("beginning-of-defun"),
            cmds.id("sql-beginning-of-statement"),
        ),
        (cmds.id("end-of-defun"), cmds.id("sql-end-of-statement")),
    ]);
    // lisp/progmodes/compile.el.
    let compilation = km.create("compilation-mode-map", Some(special));
    for (k, c) in [
        ("g", "recompile"),
        ("C-c C-k", "kill-compilation"),
        ("RET", "compile-goto-error"),
        ("C-c C-c", "compile-goto-error"),
        ("C-o", "compilation-display-error"),
        ("M-n", "compilation-next-error"),
        ("M-}", "compilation-next-file"),
        ("M-{", "compilation-previous-file"),
        ("C-c C-f", "next-error-follow-minor-mode"),
        ("M-p", "compilation-previous-error"),
        ("TAB", "compilation-next-error"),
        ("S-TAB", "compilation-previous-error"),
        ("n", "next-error-no-select"),
        ("p", "previous-error-no-select"),
    ] {
        bind(km, compilation, k, c);
    }
    // lisp/progmodes/xref.el's `xref--xref-buffer-mode-map`.
    let occur = km.create("occur-mode-map", Some(special));
    for (k, c) in [
        ("n", "next-error-no-select"),
        ("p", "previous-error-no-select"),
        ("M-n", "occur-next"),
        ("M-p", "occur-prev"),
        ("RET", "occur-mode-goto-occurrence"),
        ("o", "occur-mode-goto-occurrence-other-window"),
        ("C-o", "occur-mode-display-occurrence"),
        ("g", "occur-revert-function"),
    ] {
        bind(km, occur, k, c);
    }

    let xref = km.create("xref--xref-buffer-mode-map", Some(special));
    for (k, c) in [
        ("n", "xref-next-line"),
        ("p", "xref-prev-line"),
        ("N", "xref-next-group"),
        ("P", "xref-prev-group"),
        ("RET", "xref-goto-xref"),
        ("TAB", "xref-quit-and-goto-xref"),
        ("C-o", "xref-show-location-at-point"),
        (".", "xref-next-line"),
        (",", "xref-prev-line"),
        ("M-,", "xref-quit-and-pop-marker-stack"),
        ("r", "xref-query-replace-in-results"),
    ] {
        bind(km, xref, k, c);
    }
    // lisp/progmodes/flymake.el's `flymake-diagnostics-buffer-mode-map`.
    let flymake = km.create("flymake-diagnostics-buffer-mode-map", Some(special));
    for (k, c) in [
        ("RET", "flymake-goto-diagnostic"),
        ("SPC", "flymake-show-diagnostic"),
        ("C-o", "flymake-show-diagnostic"),
        ("n", "next-error-this-buffer-no-select"),
        ("p", "previous-error-this-buffer-no-select"),
    ] {
        bind(km, flymake, k, c);
    }
    // lisp/minibuffer.el's `completion-in-region-mode-map`; its RET
    // chooses only a selected candidate.
    let cir = km.create("completion-in-region-mode-map", None);
    for (k, c) in [
        ("TAB", "completion-at-point"),
        ("M-<up>", "minibuffer-previous-completion"),
        ("M-<down>", "minibuffer-next-completion"),
        ("M-RET", "minibuffer-choose-completion"),
        ("RET", "minibuffer-choose-completion"),
    ] {
        bind(km, cir, k, c);
    }
    // diff-mode's keys that work in any diff: as they are in a read-only
    // one, and with Meta in any.
    let diff_keys = [
        ("n", "diff-hunk-next"),
        ("p", "diff-hunk-prev"),
        ("N", "diff-file-next"),
        ("P", "diff-file-prev"),
        ("}", "diff-file-next"),
        ("{", "diff-file-prev"),
        ("TAB", "diff-hunk-next"),
        ("S-TAB", "diff-hunk-prev"),
        ("RET", "diff-goto-source"),
        ("o", "diff-goto-source"),
    ];
    let diff = km.create("diff-mode-shared-map", None);
    for (k, c) in diff_keys {
        bind(km, diff, k, c);
    }
    // A read-only diff's keys, such as `*Diff*`'s: the shared ones over
    // special-mode's (`diff-read-only-map`).
    let diff_read_only = km.create("diff-read-only-map", Some(special));
    for (k, c) in diff_keys {
        bind(km, diff_read_only, k, c);
    }
    // Any diff's keys: the shared ones with Meta, but not special-mode's,
    // so that `M-DEL` and the like stay global.
    let diff_mode = km.create("diff-mode-map", None);
    bind(km, diff_mode, "C-c C-c", "diff-goto-source");
    bind(km, diff_mode, "C-c C-f", "next-error-follow-minor-mode");
    for (k, c) in diff_keys {
        bind(km, diff_mode, &format!("M-{k}"), c);
    }
    // c-ts-base-mode's keys, which c-ts-mode's map and c++-ts-mode's
    // inherit.
    let c_base = km.create("c-ts-base-mode-map", Some(prog));
    for (k, c) in [
        ("C-c C-q", "c-ts-mode-indent-defun"),
        ("C-c .", "c-ts-mode-set-style"),
        ("C-c C-c", "comment-region"),
        ("C-c C-k", "c-ts-mode-toggle-comment-style"),
    ] {
        bind(km, c_base, k, c);
    }
    km.create("c-ts-mode-map", Some(c_base));
    km.create("c++-ts-mode-map", Some(c_base));
    let python = km.create("python-ts-mode-map", Some(prog));
    bind(km, python, "C-M-h", "python-mark-defun");
    bind(km, python, "DEL", "python-indent-dedent-line-backspace");
    // css-ts-mode, html-ts-mode, and mhtml-ts-mode.
    let css_mode = km.create("css-ts-mode-map", Some(prog));
    bind(km, css_mode, "C-c C-f", "css-cycle-color-format");
    let html_mode = km.create("html-ts-mode-map", None);
    // sgml-mode's keys: `/`, and the characters a named entity could
    // stand for.
    bind(km, html_mode, "/", "sgml-slash");
    let name_self = cmds.id("sgml-maybe-name-self");
    for c in '\u{80}'..='\u{ff}' {
        let key = Key::plain(KeyCode::Char(c));
        km.bind_seq(html_mode, &[key], Binding::Command(name_self));
    }
    let mhtml_mode = km.create("mhtml-ts-mode-map", Some(html_mode));
    bind(km, mhtml_mode, "C-c C-f", "css-cycle-color-format");
    bind(km, mhtml_mode, "M-q", "mhtml-ts-mode--switch-fill-defun");
    // markdown-ts-mode's keys: its TAB cycles a heading's subtree there
    // and does nothing elsewhere; S-TAB is outline-minor-mode's.
    let markdown = km.create("markdown-ts-mode-map", None);
    for (k, c) in [
        ("TAB", "markdown-ts-outline-cycle"),
        ("S-TAB", "outline-cycle-buffer"),
        ("RET", "markdown-ts-newline"),
        ("M-RET", "markdown-ts-insert-list-item"),
        ("M-<left>", "markdown-ts-promote"),
        ("M-<right>", "markdown-ts-demote"),
        ("M-<up>", "markdown-ts-move-subtree-up"),
        ("M-<down>", "markdown-ts-move-subtree-down"),
        ("C-c C-n", "outline-next-heading"),
        ("C-c C-p", "outline-previous-heading"),
        ("C-c C-u", "outline-up-heading"),
        ("C-c C-f", "outline-forward-same-level"),
        ("C-c C-b", "outline-backward-same-level"),
        ("C-c C-c", "markdown-ts-toggle-checkbox"),
        ("C-c C-r", "markdown-ts-renumber-list"),
        ("C-c C-x C-f", "markdown-ts-emphasize"),
        ("C-c C-x C-v", "markdown-ts-toggle-inline-images"),
        ("C-c C-x C-m", "markdown-ts-toggle-hide-markup"),
        ("C-c C-,", "markdown-ts-insert-structure"),
        ("C-c C-v n", "markdown-ts-move-to-next-code-block"),
        ("C-c C-v p", "markdown-ts-move-to-previous-code-block"),
        // markdown-ts-code-block-in-context-mode's, which do what they do
        // elsewhere outside a code block.
        ("M-.", "markdown-ts--code-block-xref-find-definitions"),
        ("C-j", "markdown-ts--code-block-newline"),
        ("M-q", "markdown-ts--code-block-fill-paragraph"),
    ] {
        bind(km, markdown, k, c);
    }
    let table = km.create("markdown-ts-in-table-mode-map", None);
    for (k, c) in [
        ("TAB", "markdown-ts-table-next-cell"),
        ("S-TAB", "markdown-ts-table-previous-cell"),
        ("RET", "markdown-ts-table-next-row"),
        ("S-RET", "markdown-ts-table-previous-row"),
        ("M-RET", "markdown-ts-table-insert-row-below"),
        ("M-S-<up>", "markdown-ts-table-insert-row-above"),
        ("M-S-<down>", "markdown-ts-table-delete-row"),
        ("M-<up>", "markdown-ts-table-move-row-up"),
        ("M-<down>", "markdown-ts-table-move-row-down"),
        ("M-S-<right>", "markdown-ts-table-insert-column-left"),
        ("M-S-<left>", "markdown-ts-table-delete-column"),
        ("M-<left>", "markdown-ts-table-move-column-left"),
        ("M-<right>", "markdown-ts-table-move-column-right"),
        ("C-c C-c", "markdown-ts-table-align-table"),
        ("C-c C-t a", "markdown-ts-table-align-column"),
        ("C-c C-t t", "markdown-ts-table-transpose-table"),
    ] {
        bind(km, table, k, c);
    }
    // Suppress self-insertion, including non-ASCII keys. Copy the
    // special bindings since a map's default precedes its parent.
    let view = km.create("markdown-ts-view-mode-map", None);
    km.get_mut(view).map = km.get(special).map.clone();
    km.get_mut(view).default = Some(cmds.id("undefined"));
    for (k, c) in [
        ("TAB", "markdown-ts-outline-cycle"),
        ("S-TAB", "outline-cycle-buffer"),
        ("C-c C-n", "outline-next-heading"),
        ("C-c C-p", "outline-previous-heading"),
        ("C-c C-u", "outline-up-heading"),
        ("C-c C-f", "outline-forward-same-level"),
        ("C-c C-b", "outline-backward-same-level"),
        ("C-c C-x C-v", "markdown-ts-toggle-inline-images"),
        ("C-c C-x C-m", "markdown-ts-toggle-hide-markup"),
        ("C-c C-v n", "markdown-ts-move-to-next-code-block"),
        ("C-c C-v p", "markdown-ts-move-to-previous-code-block"),
        ("n", "outline-next-heading"),
        ("p", "outline-previous-heading"),
        ("u", "outline-up-heading"),
        ("f", "outline-forward-same-level"),
        ("b", "outline-backward-same-level"),
        ("g", "ignore"),
    ] {
        bind(km, view, k, c);
    }
    let apropos = km.create("apropos-mode-map", Some(special));
    for (k, c) in [
        ("RET", "apropos-follow"),
        ("n", "apropos-next-symbol"),
        ("p", "apropos-previous-symbol"),
    ] {
        bind(km, apropos, k, c);
    }
    let rectangle = km.create("rectangle-mark-mode-map", None);
    bind(km, rectangle, "C-t", "string-rectangle");
    bind(km, rectangle, "C-o", "open-rectangle");
    // hi-lock-mode's keys, once a highlighting command has turned it on.
    let hi_lock = km.create("hi-lock-map", None);
    for (k, c) in [
        ("C-x w h", "highlight-regexp"),
        ("C-x w .", "highlight-symbol-at-point"),
        ("C-x w r", "unhighlight-regexp"),
    ] {
        bind(km, hi_lock, k, c);
    }
    let comps = km.create("completion-list-mode-map", Some(special));
    for (k, c) in [
        ("RET", "choose-completion"),
        ("C-g", "delete-completion-window"),
        ("q", "quit-window"),
        ("n", "next-line"),
        ("p", "previous-line"),
        // There's nothing to make again.
        ("g", "undefined"),
    ] {
        bind(km, comps, k, c);
    }
    global
}

/// The keymaps of the minor modes buffer `b` has on:
/// completion-in-region-mode's, hi-lock-mode's, Markdown's table keys
/// and diff-mode's keys in a read-only diff (`diff-mode-read-only`).
pub fn minor_mode_maps(ed: &Editor, b: BufferId) -> Vec<KeymapId> {
    let mut maps = Vec::new();
    if ed
        .lsp
        .capf
        .as_ref()
        .is_some_and(|s| s.in_region && s.buffer == b)
    {
        maps.extend(ed.keymaps.by_name("completion-in-region-mode-map"));
    }
    if ed.buf(b).view.is_some() {
        maps.extend(ed.keymaps.by_name("view-mode-map"));
    }
    if ed.buf(b).rectangle_mark {
        maps.extend(ed.keymaps.by_name("rectangle-mark-mode-map"));
    }
    if ed.buf(b).hi_lock.mode {
        maps.extend(ed.keymaps.by_name("hi-lock-map"));
    }
    maps.extend(minor_mode_map(ed, b));
    maps
}

fn minor_mode_map(ed: &Editor, b: BufferId) -> Option<KeymapId> {
    let b = ed.buf(b);
    if b.mode == Mode::Lang(noel_syntax::Lang::Markdown) && b.markdown_in_table {
        return ed.keymaps.by_name("markdown-ts-in-table-mode-map");
    }
    if b.mode == Mode::Lang(noel_syntax::Lang::Diff) && b.is_read_only() {
        return ed.keymaps.by_name("diff-read-only-map");
    }
    None
}

/// The local keymap of a buffer's major mode.
pub fn mode_map(ed: &Editor, mode: Mode) -> Option<KeymapId> {
    let name = match mode {
        Mode::MarkdownView => "markdown-ts-view-mode-map",
        Mode::Special => "special-mode-map",
        Mode::Help => "help-mode-map",
        Mode::Messages => "messages-buffer-mode-map",
        Mode::BufferMenu => "Buffer-menu-mode-map",
        Mode::Completions => "completion-list-mode-map",
        Mode::Apropos => "apropos-mode-map",
        Mode::Compilation => "compilation-mode-map",
        Mode::Xref => "xref--xref-buffer-mode-map",
        Mode::Dired => "dired-mode-map",
        Mode::Occur => "occur-mode-map",
        Mode::FlymakeDiagnostics => "flymake-diagnostics-buffer-mode-map",
        Mode::Lang(l) => {
            use noel_syntax::Lang::*;
            match l {
                Diff => "diff-mode-map",
                Make => "makefile-gmake-mode-map",
                Sql => "sql-mode-map",
                // yaml-ts-mode, toml-ts-mode, latex-ts-mode, and typst-ts-mode
                // aren't programming modes, nor is markdown-ts-mode.
                Yaml | Toml | Latex | Typst => return None,
                Markdown => "markdown-ts-mode-map",
                C => "c-ts-mode-map",
                Cpp => "c++-ts-mode-map",
                Python => "python-ts-mode-map",
                Css | Scss => "css-ts-mode-map",
                Html | Xml | Erb | Vue | Svelte | Heex => "html-ts-mode-map",
                Mhtml | Astro => "mhtml-ts-mode-map",
                _ => "prog-mode-map",
            }
        }
        _ => return None,
    };
    ed.keymaps.by_name(name)
}
