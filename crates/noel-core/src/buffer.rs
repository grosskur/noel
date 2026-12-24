//! Buffers (design §9.2).

use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::SystemTime;

use noel_text::{FileFormat, Insertion, MarkerId, Text};
use slotmap::new_key_type;

use crate::settings::LocalSettings;

new_key_type! {
    pub struct BufferId;
}

/// Faces for a run of text, the first taking precedence where they
/// differ, as in an Emacs face list.
pub type FaceList = smallvec::SmallVec<[&'static str; 2]>;

/// Text shown in place of other text: Markdown's hidden markup.
pub type MarkupDisplays = std::sync::Arc<[(std::ops::Range<usize>, compact_str::CompactString)]>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BufferKind {
    File,
    Scratch,
    Messages,
    Minibuffer,
    Help,
    BufferList,
    Completions,
    Warnings,
    /// Any other non-file buffer.
    Special,
}

/// The major mode, which picks the mode-line name and a local keymap.
/// A file in a language with a grammar (design §15.1) gets that
/// language's mode; any other file is in text mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Text,
    Lang(noel_syntax::Lang),
    Fundamental,
    Special,
    MarkdownView,
    Messages,
    Help,
    BufferMenu,
    Completions,
    Minibuffer,
    /// `compilation-mode`, in `*compilation*`.
    Compilation,
    /// `shell-command-mode`, in `*Async Shell Command*`.
    ShellCommand,
    /// `process-menu-mode`, in `*Process List*`.
    ProcessMenu,
    /// `apropos-mode`, in `*Apropos*`.
    Apropos,
    /// `xref--xref-buffer-mode`, in `*xref*` (design §27.4).
    Xref,
    Dired,
    Occur,
    /// `flymake-diagnostics-buffer-mode` and
    /// `flymake-project-diagnostics-mode` (design §27.5).
    FlymakeDiagnostics,
}

impl Mode {
    /// The name shown in the mode line.
    pub fn name(self) -> &'static str {
        match self {
            Mode::Text => "Text",
            Mode::Lang(l) => l.info().mode_name,
            Mode::Fundamental => "Fundamental",
            Mode::MarkdownView => "Markdown View",
            Mode::Special => "Special",
            Mode::Messages => "Messages",
            Mode::Help => "Help",
            Mode::BufferMenu => "Buffer Menu",
            Mode::Completions => "Completion List",
            Mode::Minibuffer => "Minibuffer",
            Mode::Compilation => "Compilation",
            Mode::ShellCommand => "Shell",
            Mode::ProcessMenu => "Process Menu",
            Mode::Apropos => "Apropos",
            Mode::Xref => "Xref",
            Mode::Dired => "Dired by name",
            Mode::Occur => "Occur",
            Mode::FlymakeDiagnostics => "Flymake diagnostics",
        }
    }

    /// The command name of the mode, for `C-h m`.
    pub fn command(self) -> &'static str {
        match self {
            Mode::Text => "text-mode",
            Mode::Lang(l) => lang_mode_command(l),
            Mode::Fundamental => "fundamental-mode",
            Mode::MarkdownView => "markdown-ts-view-mode",
            Mode::Special => "special-mode",
            Mode::Messages => "messages-buffer-mode",
            Mode::Help => "help-mode",
            Mode::BufferMenu => "Buffer-menu-mode",
            Mode::Completions => "completion-list-mode",
            Mode::Minibuffer => "minibuffer-mode",
            Mode::Compilation => "compilation-mode",
            Mode::ShellCommand => "shell-command-mode",
            Mode::ProcessMenu => "process-menu-mode",
            Mode::Apropos => "apropos-mode",
            Mode::Xref => "xref--xref-buffer-mode",
            Mode::Dired => "dired-mode",
            Mode::Occur => "occur-mode",
            Mode::FlymakeDiagnostics => "flymake-diagnostics-buffer-mode",
        }
    }

    /// The mode whose command is `name` (`python-mode`), for oracle cases.
    /// Whether the mode stands in for one of Emacs's tree-sitter modes,
    /// whose indentation, structure motion and the like come from
    /// treesit rather than the mode's own code.
    pub fn treesit(self) -> bool {
        self.command().ends_with("-ts-mode")
    }

    pub fn from_command(name: &str) -> Option<Mode> {
        if name == "text-mode" {
            return Some(Mode::Text);
        }
        noel_syntax::LANGUAGES
            .iter()
            .map(|l| Mode::Lang(l.lang))
            .find(|m| m.command() == name)
    }

    /// The ASCII punctuation the mode's syntax table makes word
    /// characters, as the author's Emacs modes have them.
    pub fn word_punct(self) -> &'static str {
        use noel_syntax::Lang::*;
        match self {
            Mode::Lang(l) => match l {
                Php => "_",
                Elixir => "$%?~",
                Rust | C | Cpp | CSharp | Java | Json | Go | Lua => "$",
                Yaml | Toml | Proto | Terraform | Hcl | Starlark | Diff => "$%",
                // Modes built on the standard syntax table: go-mode's
                // go-dot-mod-mode, and Emacs's dockerfile-ts-mode and the
                // just modes, which the author's Emacs doesn't have, as it
                // has none for Protocol Buffers' text format.
                GoMod | GoWork | Dockerfile | Just | TextProto | Html | Mhtml | Xml | Astro
                | Erb | Vue | Svelte | Heex => "$%",
                Make | Cmake => "%",
                // markdown-ts-mode's syntax table is text mode's.
                Markdown => "$%'",
                TypeScript | Tsx | JavaScript | Python | Bash | Sql | Query | Zig | Css
                | Kotlin | Swift | Ruby | Nix | Dart | Scala | Graphql | Scss | Prisma | Latex
                | Typst | Haskell | Ocaml | OcamlInterface | Clojure | Erlang | Gleam | Fish
                | Nu | Odin | Glsl | Wgsl | Cue | Rego => "",
            },
            _ => crate::commands::motion::TEXT_WORD_PUNCT,
        }
    }

    /// The buffer's language, if its mode has one.
    pub fn lang(self) -> Option<noel_syntax::Lang> {
        match self {
            Mode::Lang(l) => Some(l),
            Mode::MarkdownView => Some(noel_syntax::Lang::Markdown),
            _ => None,
        }
    }

    /// Whether the mode sets `require-final-newline` from
    /// `mode-require-final-newline`, as Emacs's text and programming modes
    /// do; diff-mode and fundamental-mode (justfiles, in Emacs) don't.
    pub fn requires_final_newline(self) -> bool {
        match self {
            Mode::Text => true,
            Mode::Lang(l) => !matches!(l, noel_syntax::Lang::Diff | noel_syntax::Lang::Just),
            _ => false,
        }
    }

    /// Special modes are read-only and bind `q` to `quit-window`.
    pub fn is_special(self) -> bool {
        matches!(
            self,
            Mode::Messages
                | Mode::Special
                | Mode::MarkdownView
                | Mode::Help
                | Mode::BufferMenu
                | Mode::Completions
                | Mode::Compilation
                | Mode::ProcessMenu
                | Mode::Apropos
                | Mode::Xref
                | Mode::Dired
                | Mode::Occur
                | Mode::FlymakeDiagnostics
        )
    }
}

/// The command of the Emacs mode a language stands in for, as the
/// author's Emacs names it.
fn lang_mode_command(l: noel_syntax::Lang) -> &'static str {
    use noel_syntax::Lang::*;
    match l {
        Go => "go-ts-mode",
        TypeScript => "typescript-ts-mode",
        Tsx => "tsx-ts-mode",
        Rust => "rust-ts-mode",
        Yaml => "yaml-ts-mode",
        Json => "json-ts-mode",
        Sql => "sql-mode",
        Proto => "protobuf-ts-mode",
        Terraform => "terraform-mode",
        Hcl => "hcl-mode",
        Starlark => "bazel-mode",
        Bash => "bash-ts-mode",
        Make => "makefile-gmake-mode",
        Python => "python-ts-mode",
        Markdown => "markdown-ts-mode",
        Toml => "toml-ts-mode",
        C => "c-ts-mode",
        Cpp => "c++-ts-mode",
        Java => "java-ts-mode",
        JavaScript => "js-ts-mode",
        Diff => "diff-mode",
        Dockerfile => "dockerfile-ts-mode",
        GoMod => "go-mod-ts-mode",
        GoWork => "go-work-ts-mode",
        Just => "just-mode",
        TextProto => "textproto-mode",
        Query => "ts-query-mode",
        // No Emacs has it; eglot names it, beside zig-mode.
        Zig => "zig-ts-mode",
        Cmake => "cmake-ts-mode",
        Lua => "lua-ts-mode",
        CSharp => "csharp-ts-mode",
        Css => "css-ts-mode",
        Html => "html-ts-mode",
        Mhtml => "mhtml-ts-mode",
        // No built-in Emacs mode; eglot names it beside kotlin-mode.
        Kotlin => "kotlin-ts-mode",
        // No Emacs has it; named after its tree-sitter mode convention.
        Swift => "swift-ts-mode",
        Ruby => "ruby-ts-mode",
        Php => "php-ts-mode",
        Elixir => "elixir-ts-mode",
        Erb => "erb-ts-mode",
        Vue => "vue-ts-mode",
        Svelte => "svelte-ts-mode",
        Heex => "heex-ts-mode",
        Nix => "nix-ts-mode",
        Dart => "dart-ts-mode",
        Scala => "scala-ts-mode",
        Xml => "xml-ts-mode",
        Graphql => "graphql-ts-mode",
        Scss => "scss-ts-mode",
        Astro => "astro-ts-mode",
        Prisma => "prisma-ts-mode",
        Latex => "latex-ts-mode",
        Typst => "typst-ts-mode",
        Haskell => "haskell-ts-mode",
        Ocaml => "ocaml-ts-mode",
        OcamlInterface => "ocaml-interface-ts-mode",
        Clojure => "clojure-ts-mode",
        Erlang => "erlang-ts-mode",
        Gleam => "gleam-ts-mode",
        Fish => "fish-ts-mode",
        Nu => "nu-ts-mode",
        Odin => "odin-ts-mode",
        Glsl => "glsl-ts-mode",
        Wgsl => "wgsl-ts-mode",
        Cue => "cue-ts-mode",
        Rego => "rego-ts-mode",
    }
}

/// What noel knows about a visited file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileInfo {
    /// Absolute path as visited (not resolving symlinks).
    pub path: PathBuf,
    /// Canonical path, for detecting a file that is already open.
    pub truename: PathBuf,
    /// Modification time and size when last read or saved; `None` if the
    /// file didn't exist.
    pub mtime: Option<SystemTime>,
    pub size: u64,
    pub format: FileFormat,
    /// Coding is still undecided, as Emacs shows with `-` for plain
    /// ASCII files with a detected line ending.
    pub ascii_only: bool,
}

/// Auto-save bookkeeping (design §17.5).
#[derive(Clone, Debug, Default)]
pub struct AutoSave {
    /// The text tick at the last auto-save.
    pub saved_tick: u64,
    /// The auto-save file, if one was written.
    pub file: Option<PathBuf>,
}

pub struct Buffer {
    pub name: String,
    pub text: Text,
    pub kind: BufferKind,
    pub mode: Mode,
    pub file: Option<FileInfo>,
    /// The directory for `C-x C-f` prompts and subprocesses.
    pub default_directory: PathBuf,
    pub mark: Option<MarkerId>,
    pub mark_active: bool,
    /// Use a rectangle for the active region until the mark is deactivated.
    pub rectangle_mark: bool,
    /// Column of the moving corner when it extends past a short line.
    pub rectangle_column: Option<usize>,
    /// The region was activated by shift selection and is deactivated by
    /// the next unshifted motion (Emacs's `(only . OLDVAL)`).
    pub shift_selection: bool,
    pub mark_ring: VecDeque<MarkerId>,
    pub local: LocalSettings,
    pub auto_save: AutoSave,
    /// Set after the user answered the "changed on disk" question for the
    /// current edit sequence, so it isn't asked again.
    pub supersession_ok: bool,
    /// The buffer's name is managed by uniquify (file buffers that the
    /// user hasn't renamed).
    pub uniquify: bool,
    /// Overwrite mode is on (`overwrite-mode`).
    pub overwrite: bool,
    /// A header line shown above the text (`*Buffer List*`'s columns).
    pub header_line: Option<String>,
    /// The parser and syntax tree, for a language buffer that isn't too
    /// big to parse (design §15.3).
    pub syntax: Option<noel_syntax::SyntaxState>,
    /// The language `syntax` was set up for, so a mode change starts over.
    pub syntax_lang: Option<noel_syntax::Lang>,
    /// A `comment-start` the user gave when the mode had none
    /// (`comment-normalize-vars`'s question).
    pub comment_start: Option<String>,
    /// c++-ts-mode's comment style, once `c-ts-mode-toggle-comment-style`
    /// has set it: block comments, `/* */`, or line comments, `//`.
    pub block_comments: Option<bool>,
    /// In `mhtml-ts-mode`, whether a comment command has asked for the
    /// comment syntax with point in a `<script>`. Emacs's mode turns to
    /// JavaScript's comments then, which makes c-ts-common's the
    /// buffer's `comment-line-break-function`, and nothing sets that
    /// back: from then on `M-j` breaks a line as it does in a
    /// JavaScript file, anywhere in the buffer.
    pub script_comment_breaks: bool,
    /// In MHTML, whether the last comment command installed CSS's
    /// paragraph starter. A subsequent HTML comment command resets it.
    pub(crate) style_comment_starts: bool,
    /// Whether a comment command initialized sql-mode's comment-start-skip.
    pub(crate) sql_comments_normalized: bool,
    /// In php-ts-mode the first comment command fixes comment-use-syntax
    /// for both PHP and HTML, even as their delimiters change.
    pub(crate) php_comment_use_syntax: Option<bool>,
    /// Faces over byte ranges, for special buffers that noel fills: runs
    /// sorted by position that don't overlap.
    pub props: Vec<(std::ops::Range<usize>, FaceList)>,
    /// State of the buffer menu, in `*Buffer List*`.
    pub menu: Option<BufferMenu>,
    /// What the mode line shows after the mode name, each part with its
    /// face (`mode-line-process`): `:run`, `:exit [1]`.
    pub mode_line_process: Vec<(String, Option<&'static str>)>,
    /// The compilation whose output the buffer holds (`*compilation*`).
    pub compilation: Option<crate::compile::Compilation>,
    /// What the diff the buffer holds compares (`*Diff*`), for `g`.
    pub diff_source: Option<crate::commands::diff::DiffSource>,
    /// The files given for a diff's hunks whose own weren't found
    /// (`diff-remembered-files-alist`).
    pub diff_files: crate::commands::diff::RememberedFiles,
    /// What the help the buffer shows is (`*Help*`), for `g`.
    pub help: Option<crate::commands::help::HelpItem>,
    /// What the commands `*Apropos*` lists matched, for `g`.
    pub apropos: Option<crate::commands::apropos::Apropos>,
    /// The index `M-g i` built, kept until `*Rescan*`.
    pub imenu: Option<crate::commands::imenu::Cached>,
    /// The ANSI statement boundaries used by sql-mode's motion commands.
    pub(crate) sql: Option<crate::commands::sql::Statements>,
    /// What `M-s h r` and `M-s h .` highlight.
    pub hi_lock: crate::commands::hilock::HiLock,
    /// `next-error-follow-minor-mode`, and the line point was on when it
    /// last followed (`next-error-follow-last-line`).
    /// Hidden text (design §13.3), and what `outline-cycle-buffer` showed
    /// last.
    pub folds: Vec<crate::commands::outline::Fold>,
    pub outline_cycle_buffer: crate::commands::outline::CycleBuffer,
    /// `markdown-ts-in-table-mode`, checked after each command.
    pub(crate) markdown_in_table: bool,
    /// `markdown-ts-inline-images`, which a terminal has no way to show.
    pub inline_images: bool,
    /// `markdown-ts-hide-markup`, and what it shows as of a text tick.
    pub hide_markup: bool,
    pub markup_cache: std::cell::RefCell<Option<(u64, MarkupDisplays)>>,
    pub next_error_follow: bool,
    pub next_error_follow_line: Option<usize>,
    /// The language server managing the buffer, if one does (design §27).
    pub lsp: Option<crate::lsp::Managed>,
    /// What a buffer of eglot's shows: `*xref*`'s locations, or a
    /// flymake listing's diagnostics (design §27.4, §27.5).
    pub lsp_listing: Option<crate::lsp::Listing>,
    pub occur: Option<crate::commands::occur::Results>,
    pub(crate) view: Option<crate::commands::dired::View>,
    pub(crate) dired: Option<crate::commands::dired::Listing>,
}

/// The buffers listed in `*Buffer List*`, one per line, and their marks.
#[derive(Clone, Debug, Default)]
pub struct BufferMenu {
    pub entries: Vec<BufferMenuEntry>,
    pub files_only: bool,
}

/// A buffer can be marked for both saving and deletion.
#[derive(Clone, Copy, Debug)]
pub struct BufferMenuEntry {
    pub buffer: BufferId,
    pub current: bool,
    pub delete: bool,
    pub save: bool,
}

impl Buffer {
    /// The mode's name in the mode line. c-ts-mode's and c++-ts-mode's
    /// end with the comment style that is on: `C/*` or `C//`, `C++//`
    /// or `C++/*`.
    pub fn mode_name(&self) -> &'static str {
        if self.mode == Mode::Dired
            && let Some(d) = &self.dired
        {
            return d.mode_name();
        }
        match (self.mode.lang(), self.block_comments) {
            (Some(noel_syntax::Lang::C), Some(false)) => "C//",
            (Some(noel_syntax::Lang::Cpp), Some(true)) => "C++/*",
            _ => self.mode.name(),
        }
    }

    /// The mode's name in the mode line at `pos`: in `mhtml-ts-mode`,
    /// `"HTML+"`, `"HTML+JS"`, or `"HTML+CSS"` depending on the embedded
    /// language at `pos`.
    pub fn mode_name_at(&self, pos: usize) -> &'static str {
        if self.mode.lang() == Some(noel_syntax::Lang::Mhtml) {
            if let Some(m) = self.mhtml_trees() {
                return match m.language_at(&self.text, pos) {
                    noel_syntax::MhtmlLang::JavaScript => "HTML+JS",
                    noel_syntax::MhtmlLang::Css => "HTML+CSS",
                    noel_syntax::MhtmlLang::Html | noel_syntax::MhtmlLang::JsDoc => "HTML+",
                };
            }
            return "HTML+";
        }
        if self.mode.lang() == Some(noel_syntax::Lang::Php) {
            return match self.lang_at(pos) {
                Some(noel_syntax::Lang::JavaScript) => "PHP+HTML+JS",
                Some(noel_syntax::Lang::Css) => "PHP+HTML+CSS",
                Some(noel_syntax::Lang::Html) => "PHP+HTML",
                _ => "PHP",
            };
        }
        self.mode_name()
    }

    /// An `mhtml-ts-mode` buffer's embedded trees, when they are up to
    /// date with its text.
    fn mhtml_trees(&self) -> Option<&noel_syntax::MhtmlTrees> {
        self.syntax.as_ref()?.mhtml_trees_for(&self.text)
    }

    /// The syntax table used for word motion and abbreviation
    /// lookup. MHTML treats every character of a JavaScript regular
    /// expression as punctuation.
    pub(crate) fn word_mode_at(&self, pos: usize) -> Option<Mode> {
        use noel_syntax::Lang;
        if self.mode.lang() != Some(Lang::Mhtml) {
            return Some(self.mode);
        }
        let Some(page) = self.mhtml_trees() else {
            return Some(self.mode);
        };
        let lang = page.edit_lang_at(pos).lang();
        if lang == Lang::JavaScript
            && let Some(tree) = &page.js
        {
            let mut node = tree.root_node().descendant_for_byte_range(pos, pos + 1);
            while let Some(n) = node {
                if n.kind() == "regex" {
                    return None;
                }
                node = n.parent();
            }
        }
        Some(Mode::Lang(lang))
    }

    /// The language whose commands work at `pos`: the buffer's, or in
    /// `mhtml-ts-mode` that of the `<script>` or `<style>` around `pos`
    /// (a JSDoc comment being JavaScript), and HTML outside them. It
    /// reads the syntax as it stands: [`Editor::lang_at`] brings it up
    /// to date first.
    ///
    /// [`Editor::lang_at`]: crate::editor::Editor::lang_at
    pub fn lang_at(&self, pos: usize) -> Option<noel_syntax::Lang> {
        let lang = self.mode.lang()?;
        if lang.is_page() && lang != noel_syntax::Lang::Mhtml {
            return Some(
                self.syntax
                    .as_ref()
                    .and_then(|s| s.embedded_lang_at(&self.text, pos))
                    .unwrap_or(lang),
            );
        }
        if lang != noel_syntax::Lang::Mhtml {
            return Some(lang);
        }
        Some(
            self.mhtml_trees()
                .map_or(noel_syntax::Lang::Html, |m| m.edit_lang_at(pos).lang()),
        )
    }

    pub fn new(
        name: impl Into<String>,
        kind: BufferKind,
        mode: Mode,
        default_directory: PathBuf,
    ) -> Buffer {
        let mut text = Text::new();
        if matches!(kind, BufferKind::Messages | BufferKind::Completions) {
            text.set_undo_enabled(false);
        }
        Buffer {
            name: name.into(),
            text,
            kind,
            mode,
            file: None,
            default_directory,
            mark: None,
            mark_active: false,
            rectangle_mark: false,
            rectangle_column: None,
            shift_selection: false,
            mark_ring: VecDeque::new(),
            local: LocalSettings::default(),
            auto_save: AutoSave::default(),
            supersession_ok: false,
            uniquify: kind == BufferKind::File,
            overwrite: false,
            header_line: None,
            comment_start: None,
            block_comments: None,
            script_comment_breaks: false,
            style_comment_starts: false,
            sql_comments_normalized: false,
            php_comment_use_syntax: None,
            syntax: None,
            syntax_lang: None,
            props: Vec::new(),
            menu: None,
            mode_line_process: Vec::new(),
            compilation: None,
            diff_source: None,
            diff_files: Default::default(),
            help: None,
            apropos: None,
            imenu: None,
            sql: None,
            hi_lock: Default::default(),
            folds: Vec::new(),
            outline_cycle_buffer: Default::default(),
            markdown_in_table: false,
            inline_images: false,
            hide_markup: false,
            markup_cache: Default::default(),
            next_error_follow: false,
            next_error_follow_line: None,
            lsp: None,
            lsp_listing: None,
            occur: None,
            view: None,
            dired: None,
        }
    }

    pub fn point(&self) -> usize {
        self.text.point()
    }

    pub fn len(&self) -> usize {
        self.text.len()
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn is_modified(&self) -> bool {
        self.text.is_modified()
    }

    pub fn is_read_only(&self) -> bool {
        self.text.is_read_only()
    }

    /// The mark's position, active or not.
    pub fn mark_pos(&self) -> Option<usize> {
        self.mark.and_then(|m| self.text.marker(m))
    }

    /// Sets the mark (without activating it), creating its marker.
    pub fn set_mark_pos(&mut self, pos: usize) {
        match self.mark {
            Some(m) => self.text.set_marker(m, pos),
            None => self.mark = Some(self.text.add_marker(pos, Insertion::StayBefore)),
        }
    }

    /// The buffer's structure as of the last syntax update, without its
    /// tree if the text has changed since (`Editor::structure` brings the
    /// tree up to date).
    pub fn structure(&self) -> noel_syntax::Structure<'_> {
        noel_syntax::Structure::for_buffer(&self.text, self.syntax.as_ref(), self.mode.lang())
    }

    /// The active region as an ordered range.
    pub fn region(&self) -> Option<std::ops::Range<usize>> {
        if !self.mark_active {
            return None;
        }
        self.region_any()
    }

    /// The region between point and mark, active or not.
    pub fn region_any(&self) -> Option<std::ops::Range<usize>> {
        let m = self.text.clip(self.mark_pos()?);
        let p = self.point();
        Some(m.min(p)..m.max(p))
    }

    /// Whether this buffer visits a file (or will, once saved).
    pub fn is_file_buffer(&self) -> bool {
        self.file.is_some()
    }

    pub fn contents(&self) -> String {
        self.text.to_string_lossless()
    }

    /// Runs `f` with read-only status lifted, for noel's own writes into
    /// special buffers (`inhibit-read-only`).
    pub fn with_writable<R>(&mut self, f: impl FnOnce(&mut Text) -> R) -> R {
        let ro = self.text.is_read_only();
        self.text.set_read_only(false);
        let r = f(&mut self.text);
        self.text.set_read_only(ro);
        r
    }

    /// The faces of the property run covering `pos`, the first taking
    /// precedence.
    pub fn prop_faces_at(&self, pos: usize) -> &[&'static str] {
        let i = self.props.partition_point(|(r, _)| r.end <= pos);
        match self.props.get(i) {
            Some((r, f)) if r.start <= pos => f,
            _ => &[],
        }
    }

    /// Replaces the whole contents of a special buffer, without undo, and
    /// puts point at the start.
    pub fn set_contents(&mut self, s: &str) {
        self.props.clear();
        crate::commands::outline::clear(self);
        self.with_writable(|t| {
            t.widen();
            let len = t.len();
            let undo = t.undo_enabled();
            t.set_undo_enabled(false);
            t.replace(0..len, s).expect("writable");
            t.set_undo_enabled(undo);
            t.set_point(0);
        });
    }
}

impl Buffer {
    /// What hidden Markdown markup shows instead, if this buffer hides it:
    /// worked out once for each version of the text, and kept while the
    /// tree is out of date.
    pub fn markup_displays(&self) -> Option<MarkupDisplays> {
        if self.mode == Mode::Dired {
            return self.dired.as_ref()?.displays(self.text.tick());
        }
        if !self.hide_markup {
            return None;
        }
        let tick = self.text.tick();
        if let Some((t, d)) = &*self.markup_cache.borrow()
            && *t == tick
        {
            return Some(d.clone());
        }
        let tree = self.syntax.as_ref().and_then(|s| s.tree_for(&self.text))?;
        let d: MarkupDisplays =
            noel_syntax::markdown::hidden_markup(tree, &self.text, self.mode == Mode::MarkdownView)
                .into_iter()
                .map(|(r, s)| (r, compact_str::CompactString::from(s)))
                .collect();
        *self.markup_cache.borrow_mut() = Some((tick, d.clone()));
        Some(d)
    }
}
