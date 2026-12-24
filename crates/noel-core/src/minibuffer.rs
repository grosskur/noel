//! The minibuffer (design §12): prompts as nested command loops, history,
//! and completion.

use std::collections::HashMap;
use std::ops::Range;
use std::path::PathBuf;

use noel_text::{Insertion, MarkerId, Text};

use crate::buffer::{BufferKind, Mode};
use crate::command::{CmdError, CmdResult};
use crate::completion::{self, Table, Try};
use crate::editor::{Editor, Input};
use crate::key::{Key, KeyCode};
use crate::keymap::KeymapId;
use crate::settings::s;
use crate::window::WindowId;

/// Where a minibuffer input came from, with markers before and after the
/// text it was given.
#[derive(Clone, Debug)]
struct Origin {
    from: InputOrigin,
    start: MarkerId,
    end: MarkerId,
}

/// Where the first character of a minibuffer input came from, if it is
/// still there: the input it started with, or a history element.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InputOrigin {
    Initial,
    History(String),
}

/// Separate history lists, as Emacs keeps them per kind of input.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HistKind {
    Minibuffer,
    Command,
    File,
    Buffer,
    Variable,
    Function,
    Shell,
    Compile,
    QueryReplace,
    Regexp,
    /// `search-ring` and `regexp-search-ring`.
    Search,
    RegexpSearch,
    /// The FROM question of `query-replace`: the `FROM → TO` pairs, then
    /// `query-replace-history`, for one question.
    QueryReplaceFrom,
    /// `y-or-n-p`'s and `read-multiple-choice`'s questions.
    YesOrNo,
    /// `yes-or-no-p-history`.
    YesOrNoP,
    KillRing,
    /// `project--dir-history`: the known project roots, for one question.
    ProjectDir,
    /// `imenu--history-list`.
    Imenu,
    /// `face-name-history`.
    FaceName,
    /// `align-regexp-history`.
    AlignRegexp,
    /// `markdown-ts-language-history`.
    MarkdownLanguage,
}

#[derive(Clone, Debug, Default)]
pub struct Histories {
    /// Newest first.
    pub lists: HashMap<HistKind, Vec<String>>,
}

impl Histories {
    pub fn get(&self, k: HistKind) -> &[String] {
        self.lists.get(&k).map_or(&[], Vec::as_slice)
    }

    /// `add-to-history`: skips a repeat of the newest entry.
    pub fn add(&mut self, k: HistKind, s: &str, max: usize) {
        let l = self.lists.entry(k).or_default();
        if l.first().is_some_and(|f| f == s) || s.is_empty() {
            return;
        }
        l.insert(0, s.to_string());
        l.truncate(max.max(1));
    }
}

/// What `RET` requires of the input (`require-match`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Require {
    No,
    Yes,
    /// Ask for confirmation of a non-matching input (`confirm`).
    Confirm,
    /// Ask for confirmation of a non-matching input after completion
    /// (`confirm-after-completion`).
    ConfirmAfterCompletion,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CompletionAction {
    Tab,
    Word,
    Exit,
}

/// Completion for one read.
#[derive(Clone, Debug)]
pub struct Completer {
    pub table: Table,
    pub require: Require,
    /// Annotations shown after candidates in `*Completions*` (`M-x` shows
    /// key bindings).
    pub annotations: HashMap<String, String>,
}

/// The state of an active minibuffer read.
#[derive(Clone, Debug)]
pub struct MiniState {
    depth: usize,
    pub prompt: String,
    /// A byte position in the read-only prompt. The editable input
    /// starts at byte zero in the minibuffer text.
    pub prompt_point: Option<usize>,
    /// Like prompt_point, for a mark set inside the prompt.
    pub prompt_mark: Option<usize>,
    /// Faces for parts of the prompt, over `minibuffer-prompt`.
    pub prompt_faces: Vec<(std::ops::Range<usize>, &'static str)>,
    pub keymap: KeymapId,
    pub completion: Option<Completer>,
    pub history: Option<HistKind>,
    /// Preview the FROM pattern in the selected window, as a regexp
    /// when true, a literal when false.
    pub replace_regexp: Option<bool>,
    /// 0 is the input being edited; n is the nth history element; negative
    /// is the nth default (future history).
    pub history_pos: i64,
    pub saved_input: Option<String>,
    pub defaults: Vec<String>,
    /// The window selected before the minibuffer (`minibuffer-selected-window`).
    pub selected_window: WindowId,
    /// File-name input: dim the part before a `//` or `/~`.
    pub file_names: bool,
    pub shadow_end: Option<usize>,
    /// The `*Completions*` window, and whether it was created for it.
    pub completions_window: Option<(WindowId, bool)>,
    /// Buffer tick and point at the last `TAB` (`completion--attempt-state`).
    pub last_tab_state: Option<(u64, usize)>,
    /// The candidate selected in `*Completions*` with `M-<down>`.
    pub selected_candidate: Option<usize>,
    /// The minibuffer's text tick when the candidate was selected: typing
    /// deselects it (`completion-auto-deselect`).
    pub selected_tick: u64,
    /// Where the input came from, the initial input or the history element
    /// last taken, with markers around that text.
    origin: Option<Origin>,
    pub candidates: Vec<String>,
    /// Byte ranges in *Completions*, excluding padding and annotations.
    pub candidate_ranges: Vec<Range<usize>>,
    /// Where point goes after inserting a history element
    /// (`minibuffer-temporary-goal-position`): `Some(0)` if point was at
    /// the start of the input when history browsing began.
    pub history_goal: Option<usize>,
}

/// Options for [`Editor::read_from_minibuffer`].
#[derive(Clone, Debug)]
pub struct ReadOpts {
    pub initial: String,
    pub keymap: Option<KeymapId>,
    pub completion: Option<Completer>,
    pub history: Option<HistKind>,
    /// Preview the FROM pattern in the selected window, as a regexp
    /// when true, a literal when false.
    pub replace_regexp: Option<bool>,
    /// How many history elements back the input starts, so that `M-p`
    /// goes to the next (`(HISTVAR . HISTPOS)`).
    pub history_pos: i64,
    pub defaults: Vec<String>,
    pub file_names: bool,
    /// Faces for parts of the prompt, as byte ranges (the keys of a
    /// `(y or n)` question).
    pub prompt_faces: Vec<(std::ops::Range<usize>, &'static str)>,
}

impl Default for ReadOpts {
    fn default() -> ReadOpts {
        ReadOpts {
            initial: String::new(),
            keymap: None,
            completion: None,
            history: Some(HistKind::Minibuffer),
            replace_regexp: None,
            history_pos: 0,
            defaults: Vec::new(),
            file_names: false,
            prompt_faces: Vec::new(),
        }
    }
}

/// `format-prompt`: `"Switch to buffer (default foo): "`.
pub fn format_prompt(prompt: &str, default: Option<&str>) -> String {
    match default {
        Some(d) if !d.is_empty() => format!("{prompt} (default {d}): "),
        _ => format!("{prompt}: "),
    }
}

/// Some commands, such as sexp motion, scan through field boundaries.
/// Use the same scanners as in a normal buffer without putting the
/// prompt in the input, history or undo list.
pub(crate) struct MiniScan {
    pub text: Text,
    pub point: usize,
    pub mark: Option<usize>,
    pub input: usize,
}

impl MiniScan {
    pub fn set_point(&self, ed: &mut Editor, pos: usize) {
        ed.set_point(pos.saturating_sub(self.input));
        ed.mini.as_mut().unwrap().prompt_point = (pos < self.input).then_some(pos);
    }

    pub fn set_mark(&self, ed: &mut Editor, pos: usize, push: bool) {
        let p = pos.saturating_sub(self.input);
        if push {
            ed.push_mark(p, true, true);
        } else {
            ed.set_mark(p);
        }
        ed.mini.as_mut().unwrap().prompt_mark = (pos < self.input).then_some(pos);
    }
}

impl Editor {
    pub(crate) fn mini_scan(&self) -> Option<MiniScan> {
        if self.current != self.minibuffer || self.point_min() != 0 {
            return None;
        }
        let m = self.mini.as_ref()?;
        let input = m.prompt.len();
        let text = Text::from_str(&format!("{}{}", m.prompt, self.slice(0..self.text_len())));
        Some(MiniScan {
            text,
            point: m.prompt_point.unwrap_or(input + self.point()),
            mark: self
                .mark()
                .map(|p| m.prompt_mark.unwrap_or(input + p.min(self.text_len()))),
            input,
        })
    }

    pub(crate) fn check_recursive_minibuffer(&self) -> CmdResult {
        if self.mini.is_some() && !self.get::<s::EnableRecursiveMinibuffers>() {
            return Err(CmdError::user(
                "Command attempted to use minibuffer while in minibuffer",
            ));
        }
        Ok(())
    }

    fn keymap(&self, name: &str) -> KeymapId {
        self.keymaps
            .by_name(name)
            .unwrap_or_else(|| panic!("no keymap {name}"))
    }

    /// Reads a string in the minibuffer (`read-from-minibuffer`).
    pub fn read_from_minibuffer(
        &mut self,
        prompt: &str,
        opts: ReadOpts,
    ) -> Result<String, CmdError> {
        self.read_from_minibuffer_at(prompt, opts, None)
    }

    /// Like [`Editor::read_from_minibuffer`], with point starting at byte
    /// `point` of the initial input instead of its end.
    pub fn read_from_minibuffer_at(
        &mut self,
        prompt: &str,
        opts: ReadOpts,
        point: Option<usize>,
    ) -> Result<String, CmdError> {
        self.check_recursive_minibuffer()?;
        if self.exiting.is_some() || self.input_closed {
            return Err(CmdError::Quit);
        }
        let keymap = opts.keymap.unwrap_or_else(|| {
            let name = match opts.completion.as_ref().map(|c| c.require) {
                None => "minibuffer-local-map",
                Some(Require::No) if opts.file_names => "minibuffer-local-filename-completion-map",
                Some(Require::No) => "minibuffer-local-completion-map",
                Some(_) if opts.file_names => "minibuffer-local-filename-must-match-map",
                Some(_) => "minibuffer-local-must-match-map",
            };
            self.keymap(name)
        });
        // Save what the command loop of the reading command needs back
        // (Emacs's `call-interactively` and `read_minibuf` do this).
        let saved = (
            self.this_command,
            self.last_command,
            self.current_prefix_arg,
            self.this_command_keys.clone(),
        );
        let saved_selected = self.selected;
        // The selected window can itself be a minibuffer. Keep the outer
        // read intact, including history markers, undo and window point.
        let depth = self.mini.as_ref().map_or(1, |m| m.depth + 1);
        let mut selected_window = saved_selected;
        let outer = self.mini.take().map(|m| {
            if self.in_minibuffer() {
                selected_window = m.selected_window;
            }
            let saved = (m, self.minibuffer, self.mini_window, self.mini_height);
            self.push_minibuffer(depth);
            saved
        });
        let mb = self.minibuffer;
        self.buf_mut(mb).set_contents(&opts.initial);
        self.buf_mut(mb).mark_active = false;
        let origin = self.mark_origin(&opts.initial, InputOrigin::Initial);
        let len = self.buf(mb).len();
        self.buf_mut(mb).text.set_point(len);
        self.buf_mut(mb).text.set_undo_enabled(true);
        self.buf_mut(mb).text.set_modified(false);
        self.mini = Some(MiniState {
            depth,
            prompt: prompt.to_string(),
            prompt_point: None,
            prompt_mark: None,
            prompt_faces: opts.prompt_faces,
            keymap,
            completion: opts.completion,
            history: opts.history,
            replace_regexp: opts.replace_regexp,
            history_pos: opts.history_pos,
            saved_input: None,
            defaults: opts.defaults,
            selected_window,
            file_names: opts.file_names,
            shadow_end: None,
            completions_window: None,
            last_tab_state: None,
            selected_candidate: None,
            selected_tick: 0,
            candidates: Vec::new(),
            candidate_ranges: Vec::new(),
            history_goal: None,
            origin,
        });
        self.update_shadow();
        self.echo.message = None;
        self.echo.minibuffer_message = None;
        // The echo area is empty now, so the minibuffer window returns to
        // its normal height (`resize-mini-windows` grow-only).
        self.mini_height = 1;
        let (mw, mb_len) = (
            self.mini_window,
            point.unwrap_or(self.buf(mb).len()).min(self.buf(mb).len()),
        );
        let pm = self.win(mw).point;
        self.buf_mut(mb).text.set_marker(pm, mb_len);
        self.select_window(mw);
        self.needs_redisplay = true;

        // The first command in this recursive edit cannot continue an
        // outer kill or yank. Restore the outer last-command on exit.
        self.last_command = None;
        let result = self.recursive_edit();

        self.hide_completions();
        let contents = self.buf(mb).contents();
        #[cfg(target_os = "macos")]
        let contents = self
            .buffer_name_spelling(&contents, false)
            .map(str::to_owned)
            .unwrap_or(contents);
        let history = self.mini.as_ref().and_then(|m| m.history);
        // Where the input's first character came from, which Emacs keeps
        // the text properties of.
        let origin = self.mini.as_mut().and_then(|m| m.origin.take());
        self.last_input_origin = origin.and_then(|o| self.end_origin(o));
        self.mini = None;
        self.echo.minibuffer_message = None;
        self.mini_height = 1;
        self.buf_mut(mb).set_contents("");
        if let Some((m, buffer, window, height)) = outer {
            self.minibuffer = buffer;
            self.mini_window = window;
            self.mini_height = height;
            self.mini = Some(m);
        }
        // The minibuffer is outside the ordinary window tree.
        if saved_selected == self.mini_window || self.tree.contains(saved_selected) {
            self.select_window(saved_selected);
        } else {
            let w = self.tree.leaves()[0];
            self.select_window(w);
        }
        if mw != self.mini_window {
            self.free_window(mw);
            crate::commands::buffers::kill_buffer_internal(self, mb);
        }
        (
            self.this_command,
            self.last_command,
            self.current_prefix_arg,
            self.this_command_keys,
        ) = saved;
        self.needs_redisplay = true;
        // An argument not read: the command isn't recorded, but for a
        // question it asks as it runs.
        let question = matches!(history, Some(HistKind::YesOrNo | HistKind::YesOrNoP));
        if result.is_err() && !question {
            self.not_an_argument();
        }
        result?;
        if let Some(h) = history {
            let max = self.get::<s::HistoryLength>() as usize;
            self.histories.add(h, &contents, max);
        }
        // A question a command asks as it runs isn't an argument.
        if !question {
            self.record_command_history();
        }
        Ok(contents)
    }

    /// `read-string`.
    pub fn read_string(
        &mut self,
        prompt: &str,
        default: Option<&str>,
        history: HistKind,
    ) -> Result<String, CmdError> {
        let opts = ReadOpts {
            history: Some(history),
            defaults: default.map(|d| vec![d.to_string()]).unwrap_or_default(),
            ..ReadOpts::default()
        };
        let s = self.read_from_minibuffer(prompt, opts)?;
        Ok(if s.is_empty() {
            default.unwrap_or("").to_string()
        } else {
            s
        })
    }

    /// `completing-read`. An empty answer returns the first default.
    pub fn completing_read(
        &mut self,
        prompt: &str,
        candidates: Vec<String>,
        require: Require,
        initial: &str,
        history: HistKind,
        defaults: Vec<String>,
    ) -> Result<String, CmdError> {
        let completer = Completer {
            table: Table::List(candidates),
            require,
            annotations: HashMap::new(),
        };
        self.completing_read_with(prompt, completer, initial, history, defaults)
    }

    pub fn completing_read_with(
        &mut self,
        prompt: &str,
        completer: Completer,
        initial: &str,
        history: HistKind,
        defaults: Vec<String>,
    ) -> Result<String, CmdError> {
        let first = defaults.first().cloned();
        let opts = ReadOpts {
            initial: initial.to_string(),
            completion: Some(completer),
            history: Some(history),
            defaults,
            ..ReadOpts::default()
        };
        let s = self.read_from_minibuffer(prompt, opts)?;
        Ok(if s.is_empty() {
            first.unwrap_or_default()
        } else {
            s
        })
    }

    /// `read-file-name`: the prompt starts with `dir` abbreviated. Returns
    /// the expanded file name. `must_match` requires an existing file.
    pub fn read_file_name(
        &mut self,
        prompt: &str,
        dir: Option<PathBuf>,
        default: Option<PathBuf>,
        must_match: bool,
        initial: Option<&str>,
    ) -> Result<PathBuf, CmdError> {
        let dir = dir.unwrap_or_else(|| self.cur().default_directory.clone());
        let mut dir_str = self.abbreviate(&dir);
        if !dir_str.ends_with('/') {
            dir_str.push('/');
        }
        let init = match initial {
            Some(i) => format!("{dir_str}{i}"),
            None => dir_str.clone(),
        };
        let ignored = self.get::<s::CompletionIgnoredExtensions>();
        let completer = Completer {
            table: Table::Files {
                cwd: dir.clone(),
                home: self.options.paths.home.clone(),
                ignored,
            },
            require: if must_match {
                Require::Yes
            } else {
                self.confirm_nonexistent()
            },
            annotations: HashMap::new(),
        };
        let defaults: Vec<String> = default
            .as_ref()
            .map(|d| vec![self.abbreviate(d)])
            .unwrap_or_default();
        let keymap = Some(self.keymap(if must_match {
            "minibuffer-local-filename-must-match-map"
        } else {
            "minibuffer-local-filename-completion-map"
        }));
        let opts = ReadOpts {
            initial: init.clone(),
            keymap,
            completion: Some(completer),
            history: Some(HistKind::File),
            defaults,
            file_names: true,
            ..Default::default()
        };
        let point_after_dir = initial.map(|_| dir_str.len());
        let s = self.read_from_minibuffer_at(prompt, opts, point_after_dir)?;
        // An unchanged initial input means the default, if there is one.
        if let Some(d) = default
            && (s == init || s.is_empty())
        {
            return Ok(d);
        }
        let home = self.options.paths.home.clone();
        Ok(completion::expand_file_name(&s, &dir, home.as_deref()))
    }

    /// `read-buffer`, completing over buffer names.
    pub fn read_buffer(
        &mut self,
        prompt: &str,
        default: Option<&str>,
        require_match: bool,
    ) -> Result<String, CmdError> {
        let names: Vec<String> = self
            .buffer_list
            .iter()
            .map(|&b| self.buf(b).name.clone())
            .filter(|n| !n.starts_with(' '))
            .collect();
        self.read_buffer_among(prompt, default, names, require_match)
    }

    /// `read-buffer` completing over `names` only, as a predicate limits it.
    pub fn read_buffer_among(
        &mut self,
        prompt: &str,
        default: Option<&str>,
        names: Vec<String>,
        require_match: bool,
    ) -> Result<String, CmdError> {
        let p = format_prompt(prompt, default);
        let require = if require_match {
            Require::Yes
        } else {
            Require::No
        };
        let completer = Completer {
            table: self.buffer_table(names),
            require,
            annotations: HashMap::new(),
        };
        self.completing_read_with(
            &p,
            completer,
            "",
            HistKind::Buffer,
            default.map(|d| vec![d.to_string()]).unwrap_or_default(),
        )
    }

    /// A completion table of buffer names, with the internal buffers that
    /// Emacs's `internal-complete-buffer` considers.
    pub fn buffer_table(&self, names: Vec<String>) -> Table {
        let mut internal: Vec<String> = self
            .buffer_list
            .iter()
            .map(|&b| self.buf(b).name.clone())
            .filter(|n| n.starts_with(' '))
            .collect();
        internal.push(self.buf(self.minibuffer).name.clone());
        internal.push(" *Echo Area 0*".to_string());
        Table::Buffers { names, internal }
    }

    /// `y-or-n-p`: asks `prompt (y or n) ` in the minibuffer. Afterwards the
    /// echo area shows the question and the answer. While there is a
    /// `help-form`, the prompt offers `C-h` too: `(y, n or C-h) `.
    pub fn y_or_n_p(&mut self, prompt: &str) -> Result<bool, CmdError> {
        let mut p = prompt.to_string();
        if !p.is_empty() && !p.ends_with(' ') {
            p.push(' ');
        }
        // The answer keys are shown as keys, in `help-key-binding`.
        let keys: &[(&str, &str)] = if self.help_form.is_some() {
            &[("(", "y"), (", ", "n"), (" or ", "C-h")]
        } else {
            &[("(", "y"), (" or ", "n")]
        };
        let mut prompt_faces = Vec::new();
        for (before, key) in keys {
            p.push_str(before);
            prompt_faces.push((p.len()..p.len() + key.len(), "help-key-binding"));
            p.push_str(key);
        }
        p.push_str(") ");
        let km = self.keymap("y-or-n-p-map");
        let opts = ReadOpts {
            keymap: Some(km),
            history: Some(HistKind::YesOrNo),
            prompt_faces,
            ..ReadOpts::default()
        };
        let answer = self.read_from_minibuffer(&p, opts)?;
        let yes = matches!(answer.as_str(), "y" | "Y");
        self.message(format!("{p}{}", if yes { 'y' } else { 'n' }));
        Ok(yes)
    }

    /// `yes-or-no-p`: with `use-short-answers`, `y-or-n-p`; otherwise asks
    /// `prompt (yes or no) ` until the answer is `yes` or `no`, in any
    /// case. Another answer rings the bell and says `Please answer yes or
    /// no.` for two seconds.
    pub fn yes_or_no_p(&mut self, prompt: &str) -> Result<bool, CmdError> {
        if self.get::<s::UseShortAnswers>() {
            return self.y_or_n_p(prompt);
        }
        let mut p = prompt.to_string();
        if !p.is_empty() && !p.ends_with(' ') {
            p.push(' ');
        }
        p.push_str("(yes or no) ");
        loop {
            // The minibuffer's `help-form` is `minibuffer-help-form`, nil,
            // so `C-h` is the help prefix here, not the question's help.
            let opts = ReadOpts {
                history: Some(HistKind::YesOrNoP),
                ..ReadOpts::default()
            };
            let answer = self.read_from_minibuffer(&p, opts)?.to_lowercase();
            match answer.as_str() {
                "yes" => return Ok(true),
                "no" => return Ok(false),
                _ => {}
            }
            self.ding();
            self.discard_input();
            self.message("Please answer yes or no.");
            self.sleep_for(std::time::Duration::from_secs(2));
        }
    }

    /// `yes-or-no-p` with `help-form` bound to `help`, which `C-h` shows
    /// when `use-short-answers` makes it a `y-or-n-p` question.
    pub fn yes_or_no_p_with_help(&mut self, prompt: &str, help: &str) -> Result<bool, CmdError> {
        let saved = self.help_form.replace(help.to_string());
        let r = self.yes_or_no_p(prompt);
        self.help_form = saved;
        r
    }

    /// Reads one key, showing `prompt` in the echo area (`read-key`).
    pub fn read_key(&mut self, prompt: Option<&str>) -> Result<Key, CmdError> {
        if let Some(p) = prompt {
            self.message_nolog(p);
        }
        loop {
            match self.read_input(None) {
                Ok(Input::Key(k)) => {
                    if prompt.is_some() {
                        self.clear_message();
                    }
                    return Ok(k);
                }
                Ok(Input::Paste(_)) => continue,
                Err(_) => return Err(CmdError::Quit),
            }
        }
    }

    /// Reads a key sequence, as `C-h k` does, echoing as it goes.
    pub fn read_key_sequence_with_prompt(
        &mut self,
        prompt: &str,
    ) -> Result<(crate::key::KeySeq, Option<crate::command::CommandId>), CmdError> {
        self.message_nolog(prompt);
        let r = self.read_key_sequence();
        self.clear_message();
        r.map_err(|_| CmdError::Quit)
    }

    /// `read-multiple-choice` in the short form `use-short-answers` asks
    /// for: `PROMPT (yes, no, ?): ` in the minibuffer, each answer's key
    /// highlighted in its name, or on a display without faces (the batch
    /// oracle's) bracketed, `[Y]es`. A choice's key answers and `?`
    /// lists the choices with their descriptions in `*Multiple Choice
    /// Help*`; another key rings the bell and lists them too, saying
    /// `Invalid choice`; `RET` answers nothing. `choices` are `(key, name,
    /// description)`.
    pub fn read_multiple_choice(
        &mut self,
        prompt: &str,
        choices: &[(char, &str, &str)],
    ) -> Result<Option<char>, CmdError> {
        self.read_multiple_choice_with_help(prompt, choices, None)
    }

    /// [`read_multiple_choice`](Self::read_multiple_choice) showing `help`
    /// from the start, in its own buffer, instead of offering `?`.
    pub fn read_multiple_choice_with_help(
        &mut self,
        prompt: &str,
        choices: &[(char, &str, &str)],
        help: Option<RmcHelp>,
    ) -> Result<Option<char>, CmdError> {
        let batch = self.options.batch_display;
        let mut names = Vec::new();
        let mut p = format!("{prompt} (");
        let mut prompt_faces = Vec::new();
        let shown: Vec<(char, &str)> = choices
            .iter()
            .map(|c| (c.0, c.1))
            .chain(help.is_none().then_some(('?', "?")))
            .collect();
        for (i, (c, name)) in shown.iter().enumerate() {
            if i > 0 {
                p.push_str(", ");
            }
            let (alt, hl) = rmc_altered_name(*c, name, batch);
            if let Some(r) = &hl {
                prompt_faces.push((p.len() + r.start..p.len() + r.end, RMC_FACE));
            }
            p.push_str(&alt);
            names.push((alt, hl));
        }
        p.push_str("): ");
        self.rmc = Some(MultipleChoice {
            prompt: prompt.to_string(),
            choices: choices
                .iter()
                .zip(&names)
                .map(|(c, n)| (c.0, n.0.clone(), n.1.clone(), c.2.to_string()))
                .collect(),
            chosen: None,
            help: help.clone(),
        });
        if help.is_some() {
            crate::commands::minibuf::show_rmc_help(self)?;
        }
        let km = self.keymap("read-multiple-choice-map");
        let opts = ReadOpts {
            keymap: Some(km),
            prompt_faces,
            ..ReadOpts::default()
        };
        let r = self.read_from_minibuffer(&p, opts);
        let chosen = self.rmc.take().and_then(|m| m.chosen);
        let help_buffer = help.as_ref().map_or(RMC_HELP, |h| h.buffer.as_str());
        if let Some(hb) = self.find_buffer(help_buffer) {
            for w in self.windows_showing(hb) {
                crate::commands::windows::quit_window_restore(self, w);
            }
            crate::commands::buffers::kill_buffer_internal(self, hb);
        }
        r?;
        Ok(chosen)
    }

    /// `read-multiple-choice`-style prompt for one of `choices` (keys), as
    /// `kill-buffer` and `save-some-buffers` ask. `C-g` quits; other keys
    /// ask again.
    pub fn read_char_choice(&mut self, prompt: &str, choices: &[char]) -> Result<char, CmdError> {
        loop {
            self.message_nolog(prompt);
            let k = self.read_key(None)?;
            self.clear_message();
            if k == Key::ctrl('g') {
                return Err(CmdError::Quit);
            }
            let c = match k.code {
                KeyCode::Char(c) if k.mods.is_empty() => c,
                KeyCode::Del => '\u{7f}',
                KeyCode::Ret => '\r',
                KeyCode::Esc => '\u{1b}',
                _ => {
                    self.ding();
                    continue;
                }
            };
            if choices.contains(&c) {
                return Ok(c);
            }
            self.ding();
        }
    }

    // ----------------------------------------------------------------
    // Minibuffer editing support.

    pub fn minibuffer_contents(&self) -> String {
        self.buf(self.minibuffer).contents()
    }

    /// Marks the minibuffer's input `s`, just inserted, as from `from`.
    fn mark_origin(&mut self, s: &str, from: InputOrigin) -> Option<Origin> {
        if s.is_empty() {
            return None;
        }
        let t = &mut self.buf_mut(self.minibuffer).text;
        Some(Origin {
            from,
            start: t.add_marker(0, Insertion::Advance),
            end: t.add_marker(s.len(), Insertion::StayBefore),
        })
    }

    /// Where the input's first character came from, as `o` marked it:
    /// while text is inserted before none of it, and some is left, the
    /// first character is from it, as Emacs's text properties are on each.
    /// Frees `o`'s markers.
    fn end_origin(&mut self, o: Origin) -> Option<InputOrigin> {
        let t = &mut self.buf_mut(self.minibuffer).text;
        let kept = t.marker_pos(o.start) == 0 && t.marker_pos(o.end) > 0;
        t.remove_marker(o.start);
        t.remove_marker(o.end);
        kept.then_some(o.from)
    }

    pub fn set_minibuffer_contents(&mut self, s: &str) {
        if let Some(m) = &mut self.mini {
            m.prompt_point = None;
        }
        let mb = self.minibuffer;
        let len = self.buf(mb).len();
        let _ = self.buf_mut(mb).text.replace(0..len, s);
        let len = self.buf(mb).len();
        self.buf_mut(mb).text.set_point(len);
        self.update_shadow();
    }

    /// Recomputes the dimmed part of a file name.
    pub fn update_shadow(&mut self) {
        let contents = self.minibuffer_contents();
        if let Some(m) = &mut self.mini
            && m.file_names
        {
            let e = completion::shadow_end(&contents);
            m.shadow_end = if e > 0 { Some(e) } else { None };
        }
    }

    /// Shows a bracketed message after the minibuffer input
    /// (`minibuffer-message`).
    pub fn minibuffer_message(&mut self, msg: &str) {
        let timeout = self.get::<s::MinibufferMessageTimeout>() as u64;
        self.echo.minibuffer_error = false;
        self.echo.minibuffer_message = Some((
            format!(" [{msg}]"),
            Some(std::time::Instant::now() + std::time::Duration::from_secs(timeout)),
        ));
        self.echo.minibuffer_sit_for = false;
        self.needs_redisplay = true;
    }

    /// The terminal and a Mac directory can spell the same file name with
    /// composed and decomposed accents. Use the file buffer's spelling for
    /// completion and RET. Literal matches and non-file buffers keep their
    /// usual meaning, and the buffer itself is never renamed.
    #[cfg(target_os = "macos")]
    fn buffer_name_spelling(&self, input: &str, prefix: bool) -> Option<&str> {
        let Table::Buffers { names, .. } = &self.mini.as_ref()?.completion.as_ref()?.table else {
            return None;
        };
        if input.is_ascii() || self.find_buffer(input).is_some() {
            return None;
        }
        completion::macos_spelling(names, input, prefix, |name| {
            self.find_buffer(name)
                .is_some_and(|b| self.buf(b).file.is_some())
        })
    }

    /// Completion text: the minibuffer contents with any file-name shadow
    /// removed.
    fn completion_input(&self) -> (usize, String) {
        let contents = self.minibuffer_contents();
        #[cfg(target_os = "macos")]
        if let Some(spelling) = self.buffer_name_spelling(&contents, true) {
            return (0, spelling.to_string());
        }
        let start = self.mini.as_ref().and_then(|m| m.shadow_end).unwrap_or(0);
        (start, contents[start..].to_string())
    }

    /// `minibuffer-complete` (`TAB`).
    pub fn minibuffer_complete(&mut self) -> CmdResult {
        self.this_command = Some("completion-at-point");
        let Some(m) = &self.mini else { return Ok(()) };
        let Some(comp) = m.completion.clone() else {
            return Ok(());
        };
        let tick = self.buf(self.minibuffer).text.tick();
        let pt = self.buf(self.minibuffer).point();
        let state = Some((tick, pt));
        let repeat = m.last_tab_state == state;
        if let Some(m) = &mut self.mini {
            m.last_tab_state = state;
        }
        if repeat
            && self
                .mini
                .as_ref()
                .and_then(|m| m.completions_window)
                .is_some()
        {
            // A repeated TAB scrolls the completions window.
            if let Some((w, _)) = self.mini.as_ref().and_then(|m| m.completions_window) {
                crate::commands::scroll::scroll_window_or_wrap(self, w);
            }
            return Ok(());
        }
        self.do_completion(&comp, CompletionAction::Tab);
        Ok(())
    }

    pub fn minibuffer_complete_word(&mut self) {
        if let Some(comp) = self.mini.as_ref().and_then(|m| m.completion.clone()) {
            self.do_completion(&comp, CompletionAction::Word);
        }
    }

    /// `completion--do-completion`. Returns Emacs's MCE bits.
    fn do_completion(&mut self, comp: &Completer, action: CompletionAction) -> u8 {
        let expect_exact = action == CompletionAction::Exit;
        let (start, input) = self.completion_input();
        match comp.table.try_complete(&input) {
            Try::NoMatch => {
                self.hide_completions();
                self.ding();
                self.minibuffer_message("No match");
                0b000
            }
            Try::Unique => {
                self.hide_completions();
                let mb = self.minibuffer;
                let len = self.buf(mb).len();
                self.buf_mut(mb).text.set_point(len);
                if !expect_exact {
                    self.minibuffer_message("Sole completion");
                }
                0b001
            }
            Try::Completed(mut c, mut pos) => {
                // SPC stops just past the first separator added to the
                // typed prefix. A partial match can also change the prefix.
                if action == CompletionAction::Word
                    && let Some(rest) = c.strip_prefix(&input)
                    && let Some((i, sep)) = rest
                        .char_indices()
                        .find(|&(_, ch)| !crate::commands::motion::is_word_char(ch))
                {
                    pos = input.len() + i + sep.len_utf8();
                    c.truncate(pos);
                }
                // Completion may have matched a different Unicode spelling.
                // Install its bytes before applying its byte offset.
                let contents = self.minibuffer_contents();
                let completed = c != contents[start..];
                if completed {
                    let full = format!("{}{}", &contents[..start], c);
                    self.set_minibuffer_contents(&full);
                }
                // Point goes where completion puts it, in the text or not.
                let mb = self.minibuffer;
                self.buf_mut(mb).text.set_point(start + pos);
                // Point moved out of the input's last file name component.
                let boundary = match comp.table {
                    crate::completion::Table::Files { .. } => c.rfind('/').map_or(0, |i| i + 1),
                    _ => 0,
                };
                let only_changed_boundaries = !completed && pos != c.len() && pos < boundary;
                let exact = comp.table.test(&c);
                if completed || only_changed_boundaries {
                    self.hide_completions();
                    let completed = if completed { 0b100 } else { 0 };
                    completed | 0b010 | if exact { 0b001 } else { 0 }
                } else if !exact {
                    if self.get::<s::CompletionAutoHelp>() {
                        self.minibuffer_completion_help();
                    } else {
                        self.minibuffer_message("Next char not unique");
                    }
                    0b010
                } else {
                    if self.last_command == Some("completion-at-point")
                        && self.get::<s::CompletionAutoHelp>()
                    {
                        self.minibuffer_completion_help();
                    }
                    if !expect_exact {
                        self.minibuffer_message("Complete, but not unique");
                    }
                    0b011
                }
            }
        }
    }

    /// `minibuffer-complete-and-exit` (`RET` with completion).
    pub fn minibuffer_complete_and_exit(&mut self) -> CmdResult {
        // A candidate selected with `M-<down>` is put in the input first.
        self.insert_selected_completion();
        let Some(m) = &self.mini else { return Ok(()) };
        let Some(comp) = m.completion.clone() else {
            self.exit_minibuffer();
            return Ok(());
        };
        let (_, input) = self.completion_input();
        match comp.require {
            Require::No => {
                self.exit_minibuffer();
            }
            Require::Confirm => {
                if input.is_empty()
                    || comp.table.test(&input)
                    || self.last_command == Some("minibuffer-complete-and-exit")
                {
                    self.exit_minibuffer();
                } else {
                    self.minibuffer_message("Confirm");
                }
            }
            Require::ConfirmAfterCompletion => {
                let exists = input.is_empty() || comp.table.test(&input);
                let after_completion = matches!(
                    self.last_command,
                    Some(
                        "completion-at-point" | "minibuffer-complete" | "minibuffer-complete-word"
                    )
                );
                if exists
                    || !after_completion
                    || self.last_command == Some("minibuffer-complete-and-exit")
                {
                    self.exit_minibuffer();
                } else {
                    self.minibuffer_message("Confirm");
                }
            }
            Require::Yes => {
                if input.is_empty() || comp.table.test(&input) {
                    self.exit_minibuffer();
                    return Ok(());
                }
                let bits = self.do_completion(&comp, CompletionAction::Exit);
                if bits == 0b001 || bits == 0b011 || bits == 0b111 {
                    self.exit_minibuffer();
                }
            }
        }
        Ok(())
    }

    pub fn exit_minibuffer(&mut self) {
        self.loop_exit = Some(crate::editor::LoopExit::Exit);
    }

    /// `minibuffer-completion-help` (`?`, or `TAB` when it can't complete).
    pub fn minibuffer_completion_help(&mut self) {
        let Some(m) = &self.mini else { return };
        let Some(comp) = m.completion.clone() else {
            return;
        };
        let (_, input) = self.completion_input();
        let all = comp.table.all(&input);
        if all.is_empty() {
            self.ding();
            self.minibuffer_message("No match");
            self.hide_completions();
            return;
        }
        // Emacs leaves the current buffer's name out of `C-x b` lists.
        self.show_completions(all, &comp.annotations);
    }

    /// Shows the candidates `all` in `*Completions*` below the other
    /// windows, for the minibuffer being read.
    pub fn show_completions(&mut self, all: Vec<String>, annotations: &HashMap<String, String>) {
        let (text, ranges) = layout_completions(&all, annotations, self.tree.width as usize);
        let (_, input) = self.completion_input();
        let prefix = if self.mini.as_ref().is_some_and(|m| m.file_names) {
            input.rsplit('/').next().unwrap()
        } else {
            &input
        };
        let mut props = completions_header_faces(&text);
        for (name, range) in all.iter().zip(&ranges) {
            if !prefix.is_empty()
                && let Some(rest) = name.strip_prefix(prefix)
            {
                let split = range.start + prefix.len();
                props.push((
                    range.start..split,
                    smallvec::smallvec!["completions-common-part"],
                ));
                if let Some(c) = rest.chars().next() {
                    props.push((
                        split..split + c.len_utf8(),
                        smallvec::smallvec!["completions-first-difference"],
                    ));
                }
            }
            if let Some(annotation) = annotations.get(name) {
                props.push((
                    range.end..range.end + annotation.trim_end().len(),
                    smallvec::smallvec!["completions-annotations"],
                ));
            }
        }
        let cb =
            self.get_buffer_create("*Completions*", BufferKind::Completions, Mode::Completions);
        self.buf_mut(cb).set_contents(&text);
        self.buf_mut(cb).props = props;
        self.buf_mut(cb).text.set_read_only(true);
        let lines = text.lines().count();
        let w = match self.mini.as_ref().and_then(|m| m.completions_window) {
            Some((w, _)) if self.tree.contains(w) => w,
            _ => {
                let w = crate::commands::windows::display_buffer_at_bottom(self, cb, lines);
                if let Some(m) = &mut self.mini {
                    m.completions_window = Some(w);
                }
                w.0
            }
        };
        crate::commands::windows::fit_window_to_lines(self, w, lines);
        self.set_window_start(w, 0);
        self.set_window_point(w, 0);
        if let Some(m) = &mut self.mini {
            m.candidates = all;
            m.candidate_ranges = ranges;
            m.selected_candidate = None;
        }
        self.needs_redisplay = true;
    }

    /// Deletes the `*Completions*` window if the minibuffer created it.
    pub fn hide_completions(&mut self) {
        let Some(m) = &mut self.mini else { return };
        let Some((w, created)) = m.completions_window.take() else {
            return;
        };
        m.selected_candidate = None;
        if created && self.tree.contains(w) && !self.tree.is_single() {
            let min = self.min_size();
            if self.tree.delete(w, min).is_ok() {
                self.free_window(w);
            }
        } else if self.tree.contains(w) {
            crate::commands::windows::quit_window_restore(self, w);
        }
        self.needs_redisplay = true;
    }

    /// `minibuffer-next-completion` / `minibuffer-previous-completion`.
    pub fn minibuffer_move_completion(&mut self, delta: i64) {
        let Some(m) = &self.mini else { return };
        if m.completions_window.is_none() {
            self.minibuffer_completion_help();
        }
        let Some(m) = &self.mini else { return };
        let n = m.candidates.len() as i64;
        if n == 0 {
            return;
        }
        // Typing moves point just past the old candidate. Moving back
        // from there lands on that candidate, moving forward skips it.
        let from = m.selected_candidate.map(|i| i as i64).or_else(|| {
            let (w, _) = m.completions_window?;
            let pt = self.window_point(w);
            let i = m.candidate_ranges.iter().position(|r| r.end == pt)?;
            Some(i as i64 + i64::from(delta < 0))
        });
        let next = match from {
            None if delta > 0 => 0,
            None => n - 1,
            Some(i) => (i + delta).rem_euclid(n),
        };
        let m = self.mini.as_mut().unwrap();
        m.selected_candidate = Some(next as usize);
        let cand = m.candidates[next as usize].clone();
        let file_names = m.file_names;
        if let Some((w, _)) = m.completions_window {
            let pos = m.candidate_ranges[next as usize].start;
            self.set_window_point(w, pos);
        }
        // `minibuffer-completion-auto-choose`: the candidate replaces the
        // input.
        if self.get::<s::MinibufferCompletionAutoChoose>() {
            let (start, input) = self.completion_input();
            let boundary = if file_names {
                input.rfind('/').map_or(0, |b| b + 1)
            } else {
                0
            };
            let contents = self.minibuffer_contents();
            let full = format!("{}{}", &contents[..start + boundary], cand);
            self.set_minibuffer_contents(&full);
        }
        let tick = self.buf(self.minibuffer).text.tick();
        if let Some(m) = &mut self.mini {
            m.selected_tick = tick;
        }
        self.needs_redisplay = true;
    }

    /// Puts the candidate selected with `M-<down>` in the input; returns
    /// false if none is selected.
    pub fn insert_selected_completion(&mut self) -> bool {
        let Some(m) = &self.mini else { return false };
        let Some(i) = m.selected_candidate else {
            return false;
        };
        let cand = m.candidates[i].clone();
        let (start, input) = self.completion_input();
        let boundary = input
            .rfind('/')
            .filter(|_| m.file_names)
            .map_or(0, |b| b + 1);
        let contents = self.minibuffer_contents();
        let full = format!("{}{}", &contents[..start + boundary], cand);
        self.set_minibuffer_contents(&full);
        true
    }

    /// Accept the name at the completions window's point. M-RET also
    /// works at the end of a candidate after typing deselected it.
    pub fn choose_completion_at(&mut self, pos: usize, keep_open: bool) -> CmdResult {
        let Some(m) = &mut self.mini else {
            return Ok(());
        };
        let Some(i) = m
            .candidate_ranges
            .iter()
            .position(|r| r.start <= pos && pos <= r.end)
        else {
            return Err(CmdError::user("No completion here"));
        };
        let directory = m.file_names && m.candidates[i].ends_with('/');
        m.selected_candidate = Some(i);
        if let Some((w, _)) = m.completions_window {
            self.bury_buffer(self.win(w).buffer);
        }
        self.select_window(self.mini_window);
        self.insert_selected_completion();
        if directory || keep_open {
            self.hide_completions();
        } else {
            self.exit_minibuffer();
        }
        Ok(())
    }

    /// Deselects the candidate selected in `*Completions*` if the input
    /// changed since (`completion-auto-deselect`), moving the window's
    /// point past it as `completions--deselect` does.
    pub(crate) fn deselect_completion_if_typed(&mut self) {
        let tick = self.buf(self.minibuffer).text.tick();
        let Some(m) = &mut self.mini else { return };
        let Some(i) = m.selected_candidate else {
            return;
        };
        if m.selected_tick == tick {
            return;
        }
        m.selected_candidate = None;
        let end = m.candidate_ranges[i].end;
        if let Some((w, _)) = m.completions_window
            && self.tree.contains(w)
        {
            self.set_window_point(w, end);
        }
    }

    /// `previous-history-element` (`M-p`) and `next-history-element`
    /// (`M-n`), by `n` (negative for `M-n`).
    pub fn history_move(&mut self, n: i64) -> CmdResult {
        let Some(m) = &self.mini else { return Ok(()) };
        let hist: Vec<String> = m
            .history
            .map(|h| self.histories.get(h).to_vec())
            .unwrap_or_default();
        let defaults = m.defaults.clone();
        let pos = m.history_pos + n;
        if pos > hist.len() as i64 {
            return Err(CmdError::user("Beginning of history; no preceding item"));
        }
        if pos < -(defaults.len() as i64) {
            return Err(CmdError::user(if defaults.is_empty() {
                "End of history; no default available"
            } else {
                "End of defaults; no next item"
            }));
        }
        let current = self.minibuffer_contents();
        let pt = self.buf(self.minibuffer).point();
        let m = self.mini.as_mut().unwrap();
        if m.history_pos == 0 {
            m.saved_input = Some(current.clone());
        }
        if !matches!(
            self.last_command,
            Some("next-history-element" | "previous-history-element")
        ) {
            m.history_goal = if pt == 0 {
                Some(0)
            } else if pt == current.len() {
                None
            } else {
                Some(pt)
            };
        }
        m.history_pos = pos;
        let text = if pos == 0 {
            m.saved_input.clone().unwrap_or_default()
        } else if pos > 0 {
            hist[(pos - 1) as usize].clone()
        } else {
            defaults[(-pos - 1) as usize].clone()
        };
        let goal = self.mini.as_ref().and_then(|m| m.history_goal);
        self.set_minibuffer_contents(&text);
        // A history element's text keeps where it came from; the input
        // returned to (Emacs's `minibuffer-text-before-history`) doesn't.
        if let Some(o) = self.mini.as_mut().and_then(|m| m.origin.take()) {
            self.end_origin(o);
        }
        let origin = if pos > 0 {
            self.mark_origin(&text, InputOrigin::History(text.clone()))
        } else {
            None
        };
        if let Some(m) = &mut self.mini {
            m.origin = origin;
        }
        if let Some(g) = goal {
            let mb = self.minibuffer;
            let p = g.min(self.buf(mb).len());
            self.buf_mut(mb).text.set_point(p);
        }
        Ok(())
    }
}

/// Faces of the `*Completions*` header: key names in `help-key-binding`
/// and the count line, with its newline, in `shadow`.
fn completions_header_faces(text: &str) -> Vec<(std::ops::Range<usize>, crate::buffer::FaceList)> {
    let mut out = Vec::new();
    for key in ["M-RET", "M-<down>", "M-<up>"] {
        if let Some(i) = text.find(&format!(" {key} ")) {
            out.push((
                i + 1..i + 1 + key.len(),
                ["help-key-binding"].into_iter().collect(),
            ));
        }
    }
    if let Some(i) = text.find(" possible completions:\n") {
        let start = text[..i].rfind('\n').map_or(0, |n| n + 1);
        let end = i + " possible completions:\n".len();
        out.push((start..end, ["shadow"].into_iter().collect()));
    }
    out
}

/// The text of the `*Completions*` buffer, laid out as Emacs's
/// `completion--insert-strings` does for `completions-format` horizontal.
pub fn completions_buffer_text(
    all: &[String],
    annotations: &HashMap<String, String>,
    frame_width: usize,
) -> String {
    layout_completions(all, annotations, frame_width).0
}

// Track the actual extent of each name as it is displayed. Searching
// the finished text confuses prefixes, annotations and header words.
fn layout_completions(
    all: &[String],
    annotations: &HashMap<String, String>,
    frame_width: usize,
) -> (String, Vec<Range<usize>>) {
    let mut out = String::new();
    let mut ranges = Vec::with_capacity(all.len());
    out.push_str("Type M-RET on a completion to select it.\n");
    out.push_str("Type M-<down> or M-<up> to move point between completions.\n\n");
    out.push_str(&format!("{} possible completions:\n", all.len()));
    let width = |s: &str| unicode_width::UnicodeWidthStr::width(s);
    let item = |c: &String| match annotations.get(c) {
        Some(a) => format!("{c}{a}"),
        None => c.clone(),
    };
    let length = all.iter().map(|c| width(&item(c))).max().unwrap_or(0);
    let wwidth = frame_width.saturating_sub(1).max(1);
    let columns = (wwidth / (2 + length)).max(1).min((all.len() / 2).max(1));
    let colwidth = wwidth / columns;
    let mut column = 0;
    let mut first = true;
    let mut line = String::new();
    for c in all {
        let s = item(c);
        let w = width(&s);
        if !first {
            if wwidth < column + colwidth.max(w) {
                out.push_str(line.trim_end());
                out.push('\n');
                line.clear();
                column = 0;
            } else {
                // Align to the column (Emacs uses a display property).
                let cur = width(&line);
                let pad = column.saturating_sub(cur).max(1);
                line.push_str(&" ".repeat(pad));
            }
        }
        first = false;
        let start = out.len() + line.len();
        ranges.push(start..start + c.len());
        line.push_str(&s);
        column += colwidth * length.div_ceil(colwidth).max(1);
    }
    // Lines end only before the next.
    out.push_str(line.trim_end());
    (out, ranges)
}

impl Editor {
    /// What `confirm-nonexistent-file-or-buffer` asks of a file or buffer
    /// name that names nothing yet.
    pub fn confirm_nonexistent(&self) -> Require {
        match self.get::<s::ConfirmNonexistentFileOrBuffer>().as_str() {
            "nil" => Require::No,
            "after-completion" => Require::ConfirmAfterCompletion,
            _ => Require::Confirm,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Harness;

    // The batch oracle doesn't see the prompt's cells. A decomposed
    // accent in a Mac file name shares the preceding letter's column.
    #[test]
    fn switch_buffer_prompt_keeps_combining_marks_with_their_letter() {
        let mut h = Harness::new().file("Cafe\u{301}.txt", "one\n");
        h.ed.redisplay();
        assert!(h.screen().contains("Cafe\u{301}.txt      All L1"));
        let seen = std::rc::Rc::new(std::cell::RefCell::new(None));
        let s = seen.clone();
        h.ed.on_input_closed = Some(Box::new(move |ed| {
            *s.borrow_mut() = Some(crate::display::render(ed));
        }));
        h.type_keys("C-x b RET C-x b");
        let grid = seen.borrow_mut().take().unwrap();
        let row = grid.height - 1;
        let prompt = "Switch to buffer (default Cafe\u{301}.txt): ";
        assert!(grid.row_text(row).starts_with(prompt));
        assert_eq!(
            grid.cursor,
            Some((unicode_width::UnicodeWidthStr::width(prompt) as u16, row))
        );
    }

    // macOS file names can come from the directory and the keyboard in
    // different Unicode forms. The oracle recordings use Linux file names.
    #[cfg(target_os = "macos")]
    #[test]
    fn switch_buffer_finds_the_visited_macos_spelling() {
        for (name, typed) in [("Cafe\u{301}", "Café"), ("Café", "Cafe\u{301}")] {
            let mut h = Harness::new().file(&format!("{name}.txt"), "visited\n");
            let file = h.ed.current;
            h.type_keys(&format!("C-x b RET C-x b {typed}.txt RET"));
            assert_eq!(h.ed.current, file);
            h.type_keys(&format!("C-x b RET C-x b {typed} TAB RET"));
            assert_eq!(h.ed.current, file);
            assert_eq!(h.ed.cur().name, format!("{name}.txt"));
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn switch_buffer_shared_prefix_uses_the_completed_byte_offset() {
        let mut h = Harness::new()
            .file("Cafe\u{301}-a", "one\n")
            .file("Cafe\u{301}+b", "two\n");
        h.type_keys("C-x C-f Cafe\u{301}+b RET C-x b *scratch* RET");
        let seen = std::rc::Rc::new(std::cell::RefCell::new(None));
        let s = seen.clone();
        h.ed.on_input_closed = Some(Box::new(move |ed| {
            *s.borrow_mut() = Some((ed.minibuffer_contents(), ed.buf(ed.minibuffer).point()));
        }));
        h.type_keys("C-x b Café TAB");
        let prefix = "Cafe\u{301}";
        assert_eq!(*seen.borrow(), Some((prefix.into(), prefix.len())));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn find_file_completes_the_directory_spelling() {
        let mut h = Harness::new()
            .file("other", "")
            .file("Cafe\u{301}.txt", "visited\n");
        h.type_keys("C-x C-f Café TAB RET");
        assert_eq!(h.text(), "visited\n");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn switch_buffer_preserves_distinct_non_file_names() {
        let mut h = Harness::new();
        h.type_keys("C-x b Café RET x C-x b Cafe\u{301} RET y");
        assert_eq!(h.text(), "y");
        h.type_keys("C-x b Café RET");
        assert_eq!(h.text(), "x");
    }

    #[test]
    fn a_read_inside_another_gives_it_back() {
        // With recursive minibuffers, M-x in M-%'s question, after M-p
        // took a history element.
        let mut h = crate::testing::Harness::new().file("a.txt", "abc\n");
        h.type_keys("M-x set-variable RET enable-recursive-minibuffers RET t RET");
        h.type_keys("M-% a RET b RET !");
        let seen = std::rc::Rc::new(std::cell::RefCell::new(None));
        let s = seen.clone();
        h.ed.on_input_closed = Some(Box::new(move |ed: &mut Editor| {
            let input = ed.minibuffer_contents();
            *s.borrow_mut() = ed.mini.as_ref().map(|m| (m.prompt.clone(), input));
        }));
        h.type_keys("M-< M-% M-p M-x forward-char RET");
        let (prompt, input) = seen.borrow_mut().take().expect("the outer question");
        assert!(prompt.starts_with("Query replace"), "{prompt}");
        assert!(input.starts_with('a'), "{input}");
        h.ed.on_input_closed = None;
        h.type_keys("C-g");
        assert!(h.ed.mini.is_none());
        let mb = h.ed.minibuffer;
        assert_eq!(h.ed.leaked_markers(mb), 0);
    }

    #[test]
    fn completions_layout() {
        let all: Vec<String> = ["../", "./", "alpha.txt", "beta.txt", "notes.txt", "sub/"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let t = completions_buffer_text(&all, &HashMap::new(), 80);
        let lines: Vec<&str> = t.lines().collect();
        assert_eq!(lines[3], "6 possible completions:");
        assert_eq!(
            lines[4],
            "../                       ./                        alpha.txt"
        );
        assert_eq!(
            lines[5],
            "beta.txt                  notes.txt                 sub/"
        );
    }
}

/// The face of an answer's key in a `read-multiple-choice` question.
const RMC_FACE: &str = "read-multiple-choice-face";

/// Where `read-multiple-choice` lists its choices.
pub const RMC_HELP: &str = "*Multiple Choice Help*";

/// A `read-multiple-choice` question being asked: its prompt, its choices
/// as `(key, name as shown, where its key is highlighted in that,
/// description)`, and the answer once given.
#[derive(Clone, Debug)]
pub struct MultipleChoice {
    pub prompt: String,
    pub choices: Vec<(char, String, Option<std::ops::Range<usize>>, String)>,
    pub chosen: Option<char>,
    /// The caller's own help, shown from the start (`read-multiple-choice`'s
    /// HELP-STRING and SHOW-HELP).
    pub help: Option<RmcHelp>,
}

/// Help a `read-multiple-choice` question shows from the start: the
/// buffer it goes in, its text, and the faces on that.
#[derive(Clone, Debug)]
pub struct RmcHelp {
    pub buffer: String,
    pub text: String,
    pub faces: Vec<(std::ops::Range<usize>, &'static str)>,
}

/// An answer's name as `read-multiple-choice` shows it, and the part to
/// highlight: the key in the name, or `[K]`ey without faces; a key not in
/// it before it, `k name`.
fn rmc_altered_name(c: char, name: &str, batch: bool) -> (String, Option<std::ops::Range<usize>>) {
    let desc = crate::key::Key::char(c).to_string();
    let special = matches!(desc.as_str(), "ESC" | "TAB" | "RET" | "DEL" | "SPC");
    match name.char_indices().find(|&(_, x)| x == c) {
        Some((i, _)) if !special => {
            if batch {
                let up: String = c.to_uppercase().collect();
                (
                    format!("{}[{up}]{}", &name[..i], &name[i + c.len_utf8()..]),
                    None,
                )
            } else {
                (name.to_string(), Some(i..i + c.len_utf8()))
            }
        }
        _ => (format!("{desc} {name}"), (!batch).then_some(0..desc.len())),
    }
}

/// The text of `*Multiple Choice Help*` for `m`, `width` columns wide, and
/// where its keys are: the prompt, then each choice's `k: name` and
/// description, filled at column 21, side by side in columns 25 wide, laid
/// out as `rmc--show-help` lays them out, by editing the text: before
/// each choice after the first in a row of them, every line from the
/// row's start on is padded to its column, and its lines then go on the
/// ends of the row's lines, or pad new ones.
pub fn rmc_help_text(m: &MultipleChoice, width: usize) -> (String, Vec<std::ops::Range<usize>>) {
    let columns = (width / 25).max(1);
    let fill = |s: &str| -> String {
        let mut lines: Vec<String> = Vec::new();
        for word in s.split_whitespace() {
            match lines.last_mut() {
                Some(l) if l.chars().count() + 1 + word.chars().count() <= 21 => {
                    l.push(' ');
                    l.push_str(word);
                }
                _ => lines.push(word.to_string()),
            }
        }
        lines.iter().map(|l| format!("{l}\n")).collect()
    };
    let bol = |b: &str, p: usize| b[..p].rfind('\n').map_or(0, |i| i + 1);
    let eol = |b: &str, p: usize| b[p..].find('\n').map_or(b.len(), |i| p + i);
    let col = |b: &str, p: usize| b[bol(b, p)..p].chars().count();
    let next_line = |b: &str, p: usize| {
        let e = eol(b, p);
        if e < b.len() { e + 1 } else { e }
    };
    let mut buf = String::new();
    let mut start = 0;
    for (times, (c, name, _, desc)) in m.choices.iter().enumerate() {
        let mut pt = start;
        if times != 0 {
            if times % columns == 0 {
                start = buf.len();
            } else {
                while pt < buf.len() {
                    pt = eol(&buf, pt);
                    let pad = ((times % columns) * 25).saturating_sub(col(&buf, pt));
                    buf.insert_str(pt, &" ".repeat(pad));
                    pt = next_line(&buf, pt + pad);
                }
            }
        }
        let text = format!("{}{}", fill(&format!("{c}: {name}")), fill(desc));
        let at = (times % columns) * 25;
        pt = start;
        for line in text.split('\n') {
            pt = eol(&buf, pt);
            if pt != bol(&buf, pt) {
                buf.insert_str(pt, line);
                pt += line.len();
            } else {
                let pad = " ".repeat(at.saturating_sub(col(&buf, pt)));
                let s = format!("{pad}{line}\n");
                buf.insert_str(pt, &s);
                pt += s.len() - 1;
            }
            pt = next_line(&buf, pt);
        }
    }
    let head = format!("{}\n\n", m.prompt);
    let mut keys = Vec::new();
    for (c, name, hl, _) in &m.choices {
        if let (Some(r), Some(i)) = (hl, buf.find(&format!("{c}: {name}"))) {
            let at = head.len() + i + 3 + r.start;
            keys.push(at..at + r.len());
        }
    }
    (head + &buf, keys)
}
