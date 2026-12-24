//! Typed settings, Emacs's "variables" (design §9.3).
//!
//! Each setting has an Emacs name, a doc string, a kind, a scope and a
//! default. Code reads settings through typed accessors such as
//! `ed.get::<s::FillColumn>()`, never by name. Names are only for the
//! config file, `M-x set-variable` and `C-h v`.

use std::collections::HashMap;
use std::fmt;
use std::path::PathBuf;

/// A setting's value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Bool(bool),
    Int(i64),
    Str(String),
    /// One of a fixed set of symbols, e.g. `not-yanks`.
    Sym(String),
    StrList(Vec<String>),
}

impl fmt::Display for Value {
    /// Prints the value as Emacs prints Lisp values.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Value::Bool(true) => f.write_str("t"),
            Value::Bool(false) => f.write_str("nil"),
            Value::Int(n) => write!(f, "{n}"),
            Value::Str(s) => write!(f, "{s:?}"),
            Value::Sym(s) => f.write_str(s),
            Value::StrList(l) if l.is_empty() => f.write_str("nil"),
            Value::StrList(l) => {
                f.write_str("(")?;
                for (i, s) in l.iter().enumerate() {
                    if i > 0 {
                        f.write_str(" ")?;
                    }
                    write!(f, "{s:?}")?;
                }
                f.write_str(")")
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Bool,
    Int {
        min: i64,
        max: i64,
    },
    Str,
    Enum(&'static [&'static str]),
    StrList,
    /// A number of seconds, possibly fractional (`0.5`), kept as
    /// milliseconds in a [`Value::Int`]. Emacs's nil, where it means
    /// "never", is -1.
    Seconds,
}

impl Kind {
    /// Checks that `v` fits this kind.
    pub fn check(&self, v: &Value) -> Result<(), String> {
        match (self, v) {
            (Kind::Bool, Value::Bool(_))
            | (Kind::Str, Value::Str(_))
            | (Kind::StrList, Value::StrList(_)) => Ok(()),
            (Kind::Seconds, Value::Int(n)) if *n >= -1 => Ok(()),
            (Kind::Int { min, max }, Value::Int(n)) => {
                if n < min || n > max {
                    Err(format!("{n} is out of range {min}..{max}"))
                } else {
                    Ok(())
                }
            }
            (Kind::Enum(choices), Value::Sym(s)) | (Kind::Enum(choices), Value::Str(s)) => {
                if choices.contains(&s.as_str()) {
                    Ok(())
                } else {
                    Err(format!("{s:?} is not one of {}", choices.join(", ")))
                }
            }
            _ => Err(format!("expected {}", self.describe())),
        }
    }

    pub fn describe(&self) -> &'static str {
        match self {
            Kind::Bool => "a boolean",
            Kind::Int { .. } => "an integer",
            Kind::Str => "a string",
            Kind::Enum(_) => "a symbol",
            Kind::StrList => "a list of strings",
            Kind::Seconds => "a number of seconds",
        }
    }

    /// Normalizes a value read from config or the minibuffer.
    pub fn coerce(&self, v: Value) -> Value {
        match (self, v) {
            (Kind::Enum(_), Value::Str(s)) => Value::Sym(s),
            (_, v) => v,
        }
    }

    /// Parses a value typed in the minibuffer (`M-x set-variable`), written
    /// the way Emacs reads Lisp: `t`, `nil`, numbers, `"strings"`, symbols.
    pub fn parse(&self, s: &str) -> Result<Value, String> {
        let s = s.trim();
        let v = match self {
            Kind::Bool => match s {
                "nil" => Value::Bool(false),
                _ => Value::Bool(true),
            },
            Kind::Int { .. } => Value::Int(
                s.parse()
                    .map_err(|_| format!("Value {s} is not an integer"))?,
            ),
            Kind::Seconds if s == "nil" => Value::Int(-1),
            Kind::Seconds => Value::Int(
                (s.parse::<f64>()
                    .map_err(|_| format!("Value {s} is not a number"))?
                    * 1000.0)
                    .round() as i64,
            ),
            Kind::Str => Value::Str(parse_lisp_string(s).unwrap_or_else(|| s.to_string())),
            Kind::Enum(_) => Value::Sym(s.trim_start_matches('\'').to_string()),
            Kind::StrList => {
                if s == "nil" {
                    Value::StrList(Vec::new())
                } else {
                    let inner = s
                        .trim_start_matches('\'')
                        .trim_start_matches('(')
                        .trim_end_matches(')');
                    Value::StrList(
                        inner
                            .split('"')
                            .enumerate()
                            .filter(|(i, _)| i % 2 == 1)
                            .map(|(_, p)| p.to_string())
                            .collect(),
                    )
                }
            }
        };
        self.check(&v)?;
        Ok(v)
    }
}

fn parse_lisp_string(s: &str) -> Option<String> {
    let inner = s.strip_prefix('"')?.strip_suffix('"')?;
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                c => out.push(c),
            }
        } else {
            out.push(c);
        }
    }
    Some(out)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Global,
    /// May differ per buffer and per language (Emacs's automatically
    /// buffer-local variables).
    PerBuffer,
}

pub struct SettingSpec {
    pub name: &'static str,
    pub doc: &'static str,
    pub kind: Kind,
    pub scope: Scope,
    pub default: fn() -> Value,
}

/// Where a setting's value came from, for `C-h v`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Default,
    LanguageDefault(String),
    UserConfig,
    UserConfigLanguage(String),
    ProjectConfig(PathBuf),
    /// Set at runtime with `M-x set-variable` or a command.
    Runtime,
}

/// Converts a [`Value`] to a Rust type.
pub trait FromValue: Sized {
    fn from_value(v: &Value) -> Self;
}

impl FromValue for bool {
    fn from_value(v: &Value) -> bool {
        match v {
            Value::Bool(b) => *b,
            Value::StrList(l) => !l.is_empty(),
            Value::Sym(s) => s != "nil",
            _ => true,
        }
    }
}

impl FromValue for i64 {
    fn from_value(v: &Value) -> i64 {
        match v {
            Value::Int(n) => *n,
            _ => 0,
        }
    }
}

impl FromValue for String {
    fn from_value(v: &Value) -> String {
        match v {
            Value::Str(s) | Value::Sym(s) => s.clone(),
            other => other.to_string(),
        }
    }
}

impl FromValue for Vec<String> {
    fn from_value(v: &Value) -> Vec<String> {
        match v {
            Value::StrList(l) => l.clone(),
            _ => Vec::new(),
        }
    }
}

/// A typed setting.
pub trait Setting {
    const ID: SettingId;
    type T: FromValue;
}

macro_rules! define_settings {
    ($( $id:ident : $name:literal, $kind:expr, $scope:ident, $default:expr, $doc:literal; )*) => {
        /// Identifies a setting.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum SettingId { $($id),* }

        /// Typed handles for [`Editor::get`](crate::Editor::get).
        pub mod s {
            $(
                #[doc = $doc]
                pub struct $id;
            )*
        }

        pub static SPECS: &[SettingSpec] = &[
            $( SettingSpec { name: $name, doc: $doc, kind: $kind, scope: Scope::$scope, default: || $default } ),*
        ];

        impl SettingId {
            pub const ALL: &[SettingId] = &[$(SettingId::$id),*];
        }
    };
}

macro_rules! typed {
    ($($id:ident => $t:ty),* $(,)?) => {
        $( impl Setting for s::$id { const ID: SettingId = SettingId::$id; type T = $t; } )*
    };
}

const NAT: Kind = Kind::Int {
    min: 0,
    max: i64::MAX,
};

fn strs(l: &[&str]) -> Value {
    Value::StrList(l.iter().map(|s| s.to_string()).collect())
}

define_settings! {
    PageDelimiter: "page-delimiter", Kind::Str, PerBuffer, Value::Str("^\x0c".into()),
        "Regexp that matches a page boundary at the start of a line.";
    NarrowToDefunIncludeComments: "narrow-to-defun-include-comments", Kind::Bool, PerBuffer, Value::Bool(false),
        "Whether narrowing to a defun includes the comments immediately before it.";
    FillColumn: "fill-column", NAT, PerBuffer, Value::Int(70),
        "Column that filling (`M-q') wraps lines before.";
    TabWidth: "tab-width", Kind::Int { min: 1, max: 1000 }, PerBuffer, Value::Int(8),
        "Columns between tab stops, for showing tab characters.";
    IndentTabsMode: "indent-tabs-mode", Kind::Bool, PerBuffer, Value::Bool(true),
        "Whether indentation may use tab characters; otherwise only spaces.";
    IndentOffset: "indent-offset", NAT, PerBuffer, Value::Int(4),
        "Columns per indentation level in code.";
    CTsModeIndentStyle: "c-ts-mode-indent-style", Kind::Enum(&["gnu", "k&r", "linux", "bsd"]), PerBuffer, Value::Sym("gnu".into()),
        "The style C++ is indented in: where a label goes and, in `bsd', a block's braces.";
    LuaTsIndentContinuationLines: "lua-ts-indent-continuation-lines", Kind::Bool, PerBuffer, Value::Bool(true),
        "Whether a line that continues an expression in Lua is a level in; otherwise it lines up with the statement.";
    CssFontifyColors: "css-fontify-colors", Kind::Bool, PerBuffer, Value::Bool(true),
        "Whether CSS colors are highlighted with the color itself as their background.";
    MhtmlTsModeCssFontifyColors: "mhtml-ts-mode-css-fontify-colors", Kind::Bool, PerBuffer, Value::Bool(true),
        "Whether CSS colors inside <style> blocks in mhtml-ts-mode are highlighted with their color.";
    MhtmlTsModeTagRelativeIndent: "mhtml-ts-mode-tag-relative-indent", Kind::Enum(noel_syntax::TagRelativeIndent::NAMES), PerBuffer, Value::Sym("t".into()),
        "How <script> and <style> bodies indent relative to their opening tag: `t', `nil', or `ignore'.";
    MhtmlTsJsCssIndentOffset: "mhtml-ts-js-css-indent-offset", NAT, PerBuffer, Value::Int(2),
        "Extra indentation columns for <script> and <style> bodies in mhtml-ts-mode when `mhtml-ts-mode-tag-relative-indent' is `t'.";
    TruncateLines: "truncate-lines", Kind::Bool, PerBuffer, Value::Bool(false),
        "Whether long lines are cut off at the window edge instead of continued on the next screen line.";
    ConfirmNonexistentFileOrBuffer: "confirm-nonexistent-file-or-buffer", Kind::Enum(&["t", "nil", "after-completion"]), Global, Value::Sym("after-completion".into()),
        "Whether visiting a file or switching to a buffer that doesn't exist asks first; `after-completion' asks only right after completing.";
    CompilationScrollOutput: "compilation-scroll-output", Kind::Enum(&["nil", "t", "first-error"]), Global, Value::Sym("nil".into()),
        "Whether *compilation*'s window follows the output; `first-error' stops at the first error.";
    CommentEmptyLines: "comment-empty-lines", Kind::Bool, PerBuffer, Value::Bool(false),
        "Whether comment-region comments empty and blank lines too.";
    FindFileVisitTruename: "find-file-visit-truename", Kind::Bool, Global, Value::Bool(false),
        "Whether a visited file's name is its true name, with symbolic links resolved.";
    UseShortAnswers: "use-short-answers", Kind::Bool, Global, Value::Bool(false),
        "Whether questions take a key for an answer, as kill-buffer's on a modified buffer does, rather than a word.";
    HelpWindowSelect: "help-window-select", Kind::Bool, Global, Value::Bool(false),
        "Select the window that help commands show their help in.";
    WordWrap: "word-wrap", Kind::Bool, PerBuffer, Value::Bool(false),
        "Continue long lines after a space or tab rather than at the window's edge.";
    TruncatePartialWidthWindows: "truncate-partial-width-windows", NAT, Global, Value::Int(50),
        "Windows narrower than this many columns truncate long lines (0: none do, Emacs's nil).";
    ScrollConservatively: "scroll-conservatively", NAT, Global, Value::Int(0),
        "How far, in lines, redisplay scrolls to bring point back into view before recentering instead. Above 100, it never recenters.";
    ScrollMargin: "scroll-margin", NAT, Global, Value::Int(0),
        "Lines kept between point and the top or bottom of the window.";
    DuplicateLineFinalPosition: "duplicate-line-final-position", Kind::Int { min: i64::MIN, max: i64::MAX }, Global, Value::Int(0),
        "Where to put point after `duplicate-line': 0 leaves it on the original line, 1 moves it to the first new line, -1 to the last, keeping its column.";
    ScrollStep: "scroll-step", NAT, Global, Value::Int(0),
        "Lines to scroll when point leaves the window (unused while `scroll-conservatively' is set).";
    ScrollPreserveScreenPosition: "scroll-preserve-screen-position", Kind::Bool, Global, Value::Bool(false),
        "Whether scrolling commands keep point on the same screen row.";
    NextScreenContextLines: "next-screen-context-lines", NAT, Global, Value::Int(2),
        "Lines of the old screen kept visible when scrolling by a screenful.";
    ScrollErrorTopBottom: "scroll-error-top-bottom", Kind::Bool, Global, Value::Bool(false),
        "Whether scrolling at the buffer's edge first moves point there instead of signaling an error.";
    HscrollMargin: "hscroll-margin", NAT, Global, Value::Int(5),
        "Columns kept between point and the window's side before scrolling horizontally.";
    HscrollStep: "hscroll-step", NAT, Global, Value::Int(0),
        "Columns to scroll horizontally; 0 centers point.";
    CaseFoldSearch: "case-fold-search", Kind::Bool, PerBuffer, Value::Bool(true),
        "Whether searching ignores case.";
    SearchUpperCase: "search-upper-case", Kind::Enum(&["t", "nil", "not-yanks"]), Global, Value::Sym("not-yanks".into()),
        "Whether an upper-case letter in a search makes it case-sensitive; `not-yanks' ignores yanked text.";
    CaseReplace: "case-replace", Kind::Bool, Global, Value::Bool(true),
        "Whether replacing keeps the case of the text replaced.";
    KillRingMax: "kill-ring-max", Kind::Int { min: 1, max: 100_000 }, Global, Value::Int(120),
        "Most entries the kill ring holds; older ones are dropped.";
    KillWholeLine: "kill-whole-line", Kind::Bool, Global, Value::Bool(false),
        "Whether `kill-line' at the start of a line kills its line break too.";
    KillDoNotSaveDuplicates: "kill-do-not-save-duplicates", Kind::Bool, Global, Value::Bool(false),
        "Whether a kill equal to the newest kill ring entry is left out.";
    GlobalMarkRingMax: "global-mark-ring-max", Kind::Int { min: 1, max: 1000 }, Global, Value::Int(16),
        "Most positions the global mark ring holds.";
    MarkRingMax: "mark-ring-max", Kind::Int { min: 1, max: 1000 }, Global, Value::Int(16),
        "Most positions the mark ring holds.";
    SetMarkCommandRepeatPop: "set-mark-command-repeat-pop", Kind::Bool, Global, Value::Bool(false),
        "Whether repeating C-SPC after popping the mark keeps popping.";
    DeleteActiveRegion: "delete-active-region", Kind::Bool, Global, Value::Bool(true),
        "Whether deleting a character with an active region deletes the region.";
    ShiftSelectMode: "shift-select-mode", Kind::Bool, Global, Value::Bool(true),
        "Whether shifted motion keys select text with a temporary region.";
    TransientMarkMode: "transient-mark-mode", Kind::Bool, Global, Value::Bool(true),
        "Whether the region is active only after setting the mark, and highlighted.";
    ModeRequireFinalNewline: "mode-require-final-newline", Kind::Bool, Global, Value::Bool(true),
        "Whether saving adds a newline at the end if there isn't one, in text and programming modes, which set `require-final-newline' from it.";
    UniquifyBufferNameStyle: "uniquify-buffer-name-style", Kind::Enum(&["post-forward-angle-brackets", "forward", "reverse", "post-forward", "nil"]), Global, Value::Sym("post-forward-angle-brackets".into()),
        "How buffers visiting files with the same name are told apart: `name<dir>', `dir/name', `name\\dir', `name|dir', or nil for `name<2>'.";
    RequireFinalNewline: "require-final-newline", Kind::Bool, PerBuffer, Value::Bool(false),
        "Whether saving adds a newline at the end if there isn't one.";
    AutoSaveInterval: "auto-save-interval", NAT, Global, Value::Int(300),
        "Input events between auto-saves; 0 disables auto-saving by count.";
    AutoSaveTimeout: "auto-save-timeout", NAT, Global, Value::Int(30),
        "Seconds of idle time before auto-saving.";
    GlobalAutoRevertMode: "global-auto-revert-mode", Kind::Bool, Global, Value::Bool(false),
        "Whether a file buffer is reread when its file changes on disk, if it isn't modified (`M-x global-auto-revert-mode').";
    AutoRevertInterval: "auto-revert-interval", Kind::Int { min: 1, max: 86400 }, Global, Value::Int(5),
        "Seconds between `global-auto-revert-mode''s checks of the files.";
    AutoRevertVerbose: "auto-revert-verbose", Kind::Bool, Global, Value::Bool(true),
        "Whether reverting a buffer automatically says so.";
    AutoSaveDefault: "auto-save-default", Kind::Bool, Global, Value::Bool(true),
        "Whether file buffers are auto-saved.";
    FilePreciousFlag: "file-precious-flag", Kind::Bool, Global, Value::Bool(false),
        "Whether saving writes a temporary file and renames it over the original, instead of writing in place.";
    LargeFileWarningThreshold: "large-file-warning-threshold", NAT, Global, Value::Int(10_000_000),
        "Bytes above which visiting a file asks for confirmation.";
    ProcessConnectionType: "process-connection-type", Kind::Bool, Global, Value::Bool(true),
        "Use a pseudo-terminal for asynchronous process output when available.  Nil uses a pipe.";
    // Settings::new replaces this with `make -k -jN `, N from the number of
    // processors.
    CompileCommand: "compile-command", Kind::Str, PerBuffer, Value::Str("make -k ".into()),
        "Shell command `M-x compile' runs.";
    CompilationReadCommand: "compilation-read-command", Kind::Bool, Global, Value::Bool(true),
        "Whether `M-x compile' asks for the command first.";
    CompilationAskAboutSave: "compilation-ask-about-save", Kind::Bool, Global, Value::Bool(true),
        "Whether `M-x compile' asks before saving modified buffers.";
    CompilationWindowHeight: "compilation-window-height", NAT, Global, Value::Int(0),
        "Lines in a new compilation window (0: as it comes, Emacs's nil).";
    CompilationSkipThreshold: "compilation-skip-threshold", NAT, PerBuffer, Value::Int(1),
        "Messages `next-error' skips: 2 skips all but errors, 1 informational messages, 0 none.";
    FormatTimeout: "noel-format-timeout", NAT, PerBuffer, Value::Int(10),
        "Seconds a formatter may run before it is killed and the save it was formatting for is canceled; 0 means no limit.";
    ShellCommandDontEraseBuffer: "shell-command-dont-erase-buffer", Kind::Enum(&["nil", "erase", "beg-last-out", "end-last-out", "save-point"]), Global, Value::Sym("nil".into()),
        "Whether shell commands keep the old output in their output buffer. nil erases it unless it is the current buffer, and `erase' always does; the others keep it and put point at the start of the new output (`beg-last-out'), its end (`end-last-out') or where it was (`save-point').";
    AsyncShellCommandBuffer: "async-shell-command-buffer", Kind::Enum(&["confirm-kill-process", "confirm-new-buffer", "new-buffer", "confirm-rename-buffer", "rename-buffer"]), Global, Value::Sym("confirm-new-buffer".into()),
        "What `M-&' does while a command still runs in its output buffer: kill that command, use a new buffer, or rename the old one, asking first with the `confirm-' values.";
    SplitHeightThreshold: "split-height-threshold", NAT, Global, Value::Int(80),
        "Smallest window height that may be split into windows above and below each other \
         (65535: none, Emacs's nil).";
    SplitWidthThreshold: "split-width-threshold", NAT, Global, Value::Int(150),
        "Smallest window width that may be split into side-by-side windows.";
    WindowMinHeight: "window-min-height", Kind::Int { min: 1, max: 1000 }, Global, Value::Int(4),
        "Smallest window height, in lines, mode line included.";
    WindowMinWidth: "window-min-width", Kind::Int { min: 2, max: 1000 }, Global, Value::Int(10),
        "Smallest window width, in columns.";
    CommentColumn: "comment-column", NAT, PerBuffer, Value::Int(32),
        "Column for comments at the end of a line.";
    ShowParenMode: "show-paren-mode", Kind::Bool, Global, Value::Bool(true),
        "Whether matching brackets are highlighted.";
    LineNumberMode: "line-number-mode", Kind::Bool, Global, Value::Bool(true),
        "Whether the mode line shows the line number.";
    ColumnNumberMode: "column-number-mode", Kind::Bool, Global, Value::Bool(false),
        "Whether the mode line shows the column number.";
    DisplayTimeMode: "display-time-mode", Kind::Bool, Global, Value::Bool(false),
        "Whether the mode line shows the time and load average.";
    ElectricIndentMode: "electric-indent-mode", Kind::Bool, Global, Value::Bool(true),
        "Whether a newline indents the new line.";
    FrameBackgroundMode: "frame-background-mode", Kind::Enum(&["nil", "dark", "light"]), Global, Value::Sym("nil".into()),
        "Whether faces are chosen for a dark or light background; nil detects it.";
    Osc52Clipboard: "noel-osc52-clipboard", Kind::Bool, Global, Value::Bool(true),
        "Whether kills are copied to the system clipboard with OSC 52.";
    EchoKeystrokes: "echo-keystrokes", NAT, Global, Value::Int(1),
        "Seconds to wait before echoing an unfinished key sequence; 0 never echoes.";
    UndoLimit: "undo-limit", NAT, Global, Value::Int(160_000),
        "Undo history kept beyond the newest change, in bytes, before trimming.";
    UndoStrongLimit: "undo-strong-limit", NAT, Global, Value::Int(240_000),
        "Undo history never kept beyond this many bytes, except the newest change.";
    AmalgamatingUndoLimit: "amalgamating-undo-limit", NAT, Global, Value::Int(20),
        "Consecutive typed characters or deletions undone as one change.";
    GoalColumn: "goal-column", Kind::Int { min: -1, max: i64::MAX }, PerBuffer, Value::Int(-1),
        "Column to move to on other lines.  With nil, keep the current column.";
    TrackEol: "track-eol", Kind::Bool, Global, Value::Bool(false),
        "Whether vertical motion from the end of a line stays at line ends.";
    LineMoveVisual: "line-move-visual", Kind::Bool, Global, Value::Bool(true),
        "Whether `C-n' and `C-p' move by screen lines rather than lines of text.";
    NextLineAddNewlines: "next-line-add-newlines", Kind::Bool, Global, Value::Bool(false),
        "Whether `C-n' at the end of the buffer adds a line.";
    SentenceEndDoubleSpace: "sentence-end-double-space", Kind::Bool, Global, Value::Bool(true),
        "Whether a sentence ends only at punctuation followed by two spaces.";
    CompletionIgnoredExtensions: "completion-ignored-extensions", Kind::StrList, Global,
        strs(&[".o", "~", ".bin", ".lbin", ".so", ".a", ".ln", ".blg", ".bbl", ".elc", ".lof", ".glo", ".idx", ".lot", ".svn/", ".hg/", ".git/", ".bzr/", "CVS/", "_darcs/", "_MTN/", ".fmt", ".tfm", ".class", ".fas", ".lib", ".mem", ".x86f", ".sparcf", ".dfsl", ".pfsl", ".d64fsl", ".p64fsl", ".lx64fsl", ".lx32fsl", ".dx64fsl", ".dx32fsl", ".fx64fsl", ".fx32fsl", ".sx64fsl", ".sx32fsl", ".wx64fsl", ".wx32fsl", ".fasl", ".ufsl", ".fsl", ".dxl", ".lo", ".la", ".gmo", ".mo", ".toc", ".aux", ".cp", ".fn", ".ky", ".pg", ".tp", ".vr", ".cps", ".fns", ".kys", ".pgs", ".tps", ".vrs", ".pyc", ".pyo"]),
        "File name endings that completion skips when other files match.";
    CompletionAutoHelp: "completion-auto-help", Kind::Bool, Global, Value::Bool(true),
        "Whether completion that can't go further shows the possible completions.";
    HistoryLength: "history-length", NAT, Global, Value::Int(100),
        "Most entries kept in each minibuffer history.";
    MinibufferMessageTimeout: "minibuffer-message-timeout", NAT, Global, Value::Int(2),
        "Seconds a message shows after the minibuffer input.";
    MinibufferCompletionAutoChoose: "minibuffer-completion-auto-choose", Kind::Bool, Global, Value::Bool(false),
        "Whether `M-<down>' and `M-<up>' in the minibuffer also put the candidate they select in the input.";
    DisplayTime24hrFormat: "display-time-24hr-format", Kind::Bool, Global, Value::Bool(false),
        "Whether the mode line clock uses 24-hour time.";
    RingBellFunction: "ring-bell-function", Kind::Enum(&["nil", "ignore"]), Global, Value::Sym("nil".into()),
        "What ringing the bell does: nil beeps, or flashes with visible-bell; `ignore' does nothing.";
    VisibleBell: "visible-bell", Kind::Bool, Global, Value::Bool(false),
        "Whether the bell flashes the screen instead of beeping.";
    TabStopList: "tab-stop-list", Kind::StrList, Global, Value::StrList(Vec::new()),
        "Columns of tab stops for `tab-to-tab-stop'; nil means every `tab-width' columns.";
    LongLineThreshold: "long-line-threshold", NAT, Global, Value::Int(50_000),
        "Line length beyond which redisplay takes shortcuts and highlighting is turned off.";
    SyntaxMaxFileSize: "syntax-max-file-size", NAT, Global, Value::Int(5_000_000),
        "Files larger than this many bytes are not parsed or highlighted.";
    RevertWithoutQuery: "revert-without-query", Kind::StrList, Global, Value::StrList(Vec::new()),
        "File name patterns that `revert-buffer' rereads without asking.";
    SaveInterprogramPasteBeforeKill: "save-interprogram-paste-before-kill", Kind::Bool, Global, Value::Bool(false),
        "Whether the clipboard's text is saved in the kill ring before a kill replaces it.";
    InhibitStartupScreen: "inhibit-startup-screen", Kind::Bool, Global, Value::Bool(true),
        "Whether the startup screen is skipped.";
    DeleteAutoSaveFiles: "delete-auto-save-files", Kind::Bool, Global, Value::Bool(true),
        "Whether a buffer's auto-save file is deleted when the buffer is saved.";
    EnableRecursiveMinibuffers: "enable-recursive-minibuffers", Kind::Bool, Global, Value::Bool(false),
        "Whether a command may use the minibuffer while it is already active.";
    DisabledCommandFunction: "disabled-command-function", Kind::Enum(&["disabled-command-function", "nil"]), Global, Value::Sym("disabled-command-function".into()),
        "What runs in place of a disabled command: `disabled-command-function', which asks about it, or nil, which runs it.";
    BlinkMatchingParen: "blink-matching-paren", Kind::Bool, Global, Value::Bool(true),
        "Whether typing a closing bracket shows the bracket it matches.";
    // Language servers (design §27.10).
    EglotEnsure: "eglot-ensure", Kind::Bool, PerBuffer, Value::Bool(false),
        "Whether visiting a file starts an LSP server for it, as `eglot-ensure' in the mode's hook does.";
    EglotServerProgram: "eglot-server-program", Kind::StrList, PerBuffer, Value::StrList(Vec::new()),
        "The LSP server program and its arguments for the language, in place of the ones `eglot-server-programs' has for it.";
    NextErrorFunction: "next-error-function", Kind::Enum(&["nil", "flymake-goto-next-error"]), PerBuffer, Value::Sym("nil".into()),
        "What `next-error' does in the buffer: nil uses a buffer of error messages; `flymake-goto-next-error' moves through the buffer's diagnostics.";
    EglotSyncConnect: "eglot-sync-connect", Kind::Seconds, Global, Value::Int(3000),
        "Seconds starting an LSP server waits for it before going on in the background.";
    EglotConnectTimeout: "eglot-connect-timeout", Kind::Seconds, Global, Value::Int(30_000),
        "Seconds before an LSP connection attempt gives up.";
    EglotAutoreconnect: "eglot-autoreconnect", Kind::Seconds, Global, Value::Int(3000),
        "Reconnect to an LSP server that exits unexpectedly if its connection lasted this many seconds; nil never reconnects.";
    EglotAutoshutdown: "eglot-autoshutdown", Kind::Bool, Global, Value::Bool(false),
        "Whether killing the last buffer an LSP server manages shuts the server down.";
    EglotSendChangesIdleTime: "eglot-send-changes-idle-time", Kind::Seconds, Global, Value::Int(500),
        "Seconds of idleness after a change before LSP servers are told of it.";
    EglotEventsBufferSize: "eglot-events-buffer-size", NAT, Global, Value::Int(2_000_000),
        "Characters kept in an LSP server's events buffer (0 keeps none).";
    EglotExtendToXref: "eglot-extend-to-xref", Kind::Bool, Global, Value::Bool(false),
        "Whether files outside the project that cross-references visit are managed too.";
    EglotIgnoredServerCapabilities: "eglot-ignored-server-capabilities", Kind::StrList, Global, Value::StrList(Vec::new()),
        "LSP server capabilities not to use, by name (\"inlayHintProvider\").";
    EglotReportProgress: "eglot-report-progress", Kind::Enum(&["t", "messages", "nil"]), Global, Value::Sym("t".into()),
        "How LSP servers' progress shows: in the mode line (t), as messages, or not at all (nil).";
    EglotCompletionReplaceSemantics: "eglot-completion-replace-semantics", Kind::Bool, Global, Value::Bool(true),
        "Whether a completion replaces the whole symbol at point, rather than only the text before point.";
    EglotAdvertiseCancellation: "eglot-advertise-cancellation", Kind::Bool, Global, Value::Bool(true),
        "Whether LSP servers are told of requests given up on.";
    EglotStayOutOf: "eglot-stay-out-of", Kind::StrList, Global, Value::StrList(Vec::new()),
        "What LSP management leaves alone: \"flymake\", \"eldoc\", \"xref\", \"imenu\", \"refactor\".";
    JsonrpcDefaultRequestTimeout: "jsonrpc-default-request-timeout", Kind::Seconds, Global, Value::Int(10_000),
        "Seconds before an LSP request a command waits for gives up.";
    EldocIdleDelay: "eldoc-idle-delay", Kind::Seconds, Global, Value::Int(500),
        "Seconds of idleness before documentation for the thing at point is shown.";
    EldocEchoAreaUseMultilineP: "eldoc-echo-area-use-multiline-p", Kind::Enum(&["truncate-sym-name-if-fit", "t", "nil"]), Global, Value::Sym("truncate-sym-name-if-fit".into()),
        "Whether documentation in the echo area may take more than one line.";
    FlymakeIndicatorType: "flymake-indicator-type", Kind::Enum(&["auto", "margins", "fringes", "nil"]), Global, Value::Sym("auto".into()),
        "How lines with diagnostics are marked: on a terminal, `auto' and `margins' use the left margin; nil doesn't mark them.";
    FlymakeWrapAround: "flymake-wrap-around", Kind::Bool, Global, Value::Bool(true),
        "Whether moving to the next diagnostic goes on from the start after the last.";
    FlymakeSuppressZeroCounters: "flymake-suppress-zero-counters", Kind::Enum(&[":warning", ":error", ":note", "t", "nil"]), Global, Value::Sym(":warning".into()),
        "Which zero counts the mode line leaves out: those below the severity named, all (t) or none (nil).";
    RefactorConfirmation: "refactor-confirmation", Kind::Enum(&["maybe-summary", "summary", "maybe-diff", "diff", "nil"]), Global, Value::Sym("maybe-summary".into()),
        "Whether refactorings ask first: always (`summary'), only if they change files no buffer visits (`maybe-summary'), or never (nil).";
}

typed! {
    EglotEnsure => bool,
    EglotServerProgram => Vec<String>,
    NextErrorFunction => String,
    EglotSyncConnect => i64,
    EglotConnectTimeout => i64,
    EglotAutoreconnect => i64,
    EglotAutoshutdown => bool,
    EglotSendChangesIdleTime => i64,
    EglotEventsBufferSize => i64,
    EglotExtendToXref => bool,
    EglotIgnoredServerCapabilities => Vec<String>,
    EglotReportProgress => String,
    EglotCompletionReplaceSemantics => bool,
    EglotAdvertiseCancellation => bool,
    EglotStayOutOf => Vec<String>,
    JsonrpcDefaultRequestTimeout => i64,
    EldocIdleDelay => i64,
    EldocEchoAreaUseMultilineP => String,
    FlymakeIndicatorType => String,
    FlymakeWrapAround => bool,
    FlymakeSuppressZeroCounters => String,
    RefactorConfirmation => String,
}

typed! {
    FillColumn => i64,
    PageDelimiter => String,
    NarrowToDefunIncludeComments => bool,
    TabWidth => i64,
    IndentTabsMode => bool,
    IndentOffset => i64,
    CTsModeIndentStyle => String,
    LuaTsIndentContinuationLines => bool,
    CssFontifyColors => bool,
    MhtmlTsModeCssFontifyColors => bool,
    MhtmlTsModeTagRelativeIndent => String,
    MhtmlTsJsCssIndentOffset => i64,
    TruncateLines => bool,
    WordWrap => bool,
    HelpWindowSelect => bool,
    UseShortAnswers => bool,
    FindFileVisitTruename => bool,
    RingBellFunction => String,
    CommentEmptyLines => bool,
    CompilationScrollOutput => String,
    ConfirmNonexistentFileOrBuffer => String,
    TruncatePartialWidthWindows => i64,
    ScrollConservatively => i64,
    ScrollMargin => i64,
    DuplicateLineFinalPosition => i64,
    ScrollStep => i64,
    ScrollPreserveScreenPosition => bool,
    NextScreenContextLines => i64,
    ScrollErrorTopBottom => bool,
    HscrollMargin => i64,
    HscrollStep => i64,
    CaseFoldSearch => bool,
    SearchUpperCase => String,
    CaseReplace => bool,
    KillRingMax => i64,
    KillWholeLine => bool,
    KillDoNotSaveDuplicates => bool,
    GlobalMarkRingMax => i64,
    MarkRingMax => i64,
    SetMarkCommandRepeatPop => bool,
    DeleteActiveRegion => bool,
    ShiftSelectMode => bool,
    TransientMarkMode => bool,
    ModeRequireFinalNewline => bool,
    UniquifyBufferNameStyle => String,
    RequireFinalNewline => bool,
    AutoSaveInterval => i64,
    AutoSaveTimeout => i64,
    GlobalAutoRevertMode => bool,
    AutoRevertInterval => i64,
    AutoRevertVerbose => bool,
    AutoSaveDefault => bool,
    FilePreciousFlag => bool,
    LargeFileWarningThreshold => i64,
    ProcessConnectionType => bool,
    CompileCommand => String,
    CompilationReadCommand => bool,
    CompilationAskAboutSave => bool,
    CompilationWindowHeight => i64,
    CompilationSkipThreshold => i64,
    FormatTimeout => i64,
    ShellCommandDontEraseBuffer => String,
    AsyncShellCommandBuffer => String,
    SplitHeightThreshold => i64,
    SplitWidthThreshold => i64,
    WindowMinHeight => i64,
    WindowMinWidth => i64,
    CommentColumn => i64,
    ShowParenMode => bool,
    LineNumberMode => bool,
    ColumnNumberMode => bool,
    DisplayTimeMode => bool,
    ElectricIndentMode => bool,
    FrameBackgroundMode => String,
    Osc52Clipboard => bool,
    EchoKeystrokes => i64,
    UndoLimit => i64,
    UndoStrongLimit => i64,
    AmalgamatingUndoLimit => i64,
    GoalColumn => i64,
    TrackEol => bool,
    LineMoveVisual => bool,
    NextLineAddNewlines => bool,
    SentenceEndDoubleSpace => bool,
    CompletionIgnoredExtensions => Vec<String>,
    CompletionAutoHelp => bool,
    HistoryLength => i64,
    MinibufferMessageTimeout => i64,
    MinibufferCompletionAutoChoose => bool,
    DisplayTime24hrFormat => bool,
    VisibleBell => bool,
    TabStopList => Vec<String>,
    LongLineThreshold => i64,
    SyntaxMaxFileSize => i64,
    RevertWithoutQuery => Vec<String>,
    SaveInterprogramPasteBeforeKill => bool,
    InhibitStartupScreen => bool,
    DeleteAutoSaveFiles => bool,
    EnableRecursiveMinibuffers => bool,
    DisabledCommandFunction => String,
    BlinkMatchingParen => bool,
}

impl SettingId {
    pub fn spec(self) -> &'static SettingSpec {
        &SPECS[self as usize]
    }

    pub fn name(self) -> &'static str {
        self.spec().name
    }

    /// A value of this setting as Emacs prints it: seconds as seconds.
    pub fn show(self, v: &Value) -> String {
        if self == SettingId::GoalColumn && *v == Value::Int(-1) {
            return "nil".to_string();
        }
        match (self.spec().kind, v) {
            (Kind::Seconds, Value::Int(-1)) => "nil".to_string(),
            (Kind::Seconds, Value::Int(ms)) if ms % 1000 == 0 => format!("{}", ms / 1000),
            (Kind::Seconds, Value::Int(ms)) => format!("{}", *ms as f64 / 1000.0),
            _ => v.to_string(),
        }
    }

    pub fn from_name(name: &str) -> Option<SettingId> {
        SettingId::ALL.iter().copied().find(|id| id.name() == name)
    }

    /// The number this setting has for Emacs's nil, where noel's kind is a
    /// number and Emacs's value may be nil.
    pub fn nil_number(self) -> Option<i64> {
        match self {
            SettingId::TruncatePartialWidthWindows | SettingId::CompilationWindowHeight => Some(0),
            SettingId::GoalColumn => Some(-1),
            SettingId::SplitHeightThreshold => Some(65_535),
            _ => None,
        }
    }

    /// Reads a value written as Emacs writes it (`t`, `20`, `forward`,
    /// `(".")`), nil included where noel has a number for it.
    pub fn parse_emacs(self, s: &str) -> Result<Value, String> {
        match self.nil_number() {
            Some(n) if s.trim() == "nil" => Ok(Value::Int(n)),
            _ => {
                let v = self.spec().kind.parse(s)?;
                self.spec().kind.check(&v)?;
                Ok(v)
            }
        }
    }
}

/// Values set in one buffer, highest priority first in lookup.
#[derive(Clone, Debug, Default)]
pub struct LocalSettings {
    /// The offset inferred when Python mode first parsed this buffer.
    pub python_indent_offset: Option<Value>,
    /// Set at runtime (`M-x set-variable`, `C-x f`, `C-x C-q` ...).
    pub runtime: HashMap<SettingId, Value>,
    /// From the project's `.noel.toml`.
    pub project: HashMap<SettingId, Value>,
    pub project_path: Option<PathBuf>,
}

/// Global and per-language settings.
#[derive(Clone, Debug, Default)]
pub struct Settings {
    /// Set at runtime for global settings.
    pub runtime: HashMap<SettingId, Value>,
    /// The user config's `[settings]`.
    pub user: HashMap<SettingId, Value>,
    /// The user config's `[language.NAME]`.
    pub user_language: HashMap<String, HashMap<SettingId, Value>>,
    /// Built-in language defaults (phase 5).
    pub language_defaults: HashMap<String, HashMap<SettingId, Value>>,
    /// The user config's `[language.NAME.format-on-save]`.
    pub user_format_on_save: HashMap<String, crate::format::FormatOnSave>,
    defaults: Vec<Value>,
}

/// Each language's defaults from the language table (design §15.1), what
/// its Emacs mode sets locally: its indentation offset, whether it indents
/// with tabs where the mode says, and the `tab-width` of 2 that
/// yaml-ts-mode sets.
fn language_defaults() -> HashMap<String, HashMap<SettingId, Value>> {
    let mut out = HashMap::new();
    for l in noel_syntax::LANGUAGES {
        let mut m = HashMap::new();
        if let Some(tabs) = l.tabs {
            m.insert(SettingId::IndentTabsMode, Value::Bool(tabs));
        }
        if l.indent_offset > 0 {
            m.insert(SettingId::IndentOffset, Value::Int(l.indent_offset as i64));
        }
        if l.lang == noel_syntax::Lang::Yaml {
            m.insert(SettingId::TabWidth, Value::Int(2));
        }
        out.insert(l.name.to_string(), m);
    }
    out
}

/// `compile-command`'s default: `make` running jobs on fewer than two
/// thirds of the processors, rounded up, as compile.el has it.
fn default_compile_command(processors: usize) -> String {
    format!("make -k -j{} ", (processors.max(1) * 2).div_ceil(3))
}

impl Settings {
    /// The settings of an editor that may use `processors` processors.
    pub fn new(processors: usize) -> Settings {
        let mut defaults: Vec<Value> = SPECS.iter().map(|s| (s.default)()).collect();
        defaults[SettingId::CompileCommand as usize] =
            Value::Str(default_compile_command(processors));
        Settings {
            defaults,
            language_defaults: language_defaults(),
            ..Settings::default()
        }
    }

    pub fn default_value(&self, id: SettingId) -> &Value {
        &self.defaults[id as usize]
    }

    /// Looks up a setting for a buffer with the given local values and
    /// language, returning the value and where it came from.
    pub fn lookup<'a>(
        &'a self,
        id: SettingId,
        local: Option<&'a LocalSettings>,
        language: Option<&str>,
    ) -> (&'a Value, Source) {
        if id.spec().scope == Scope::Global {
            if let Some(v) = self.runtime.get(&id) {
                return (v, Source::Runtime);
            }
            if let Some(v) = self.user.get(&id) {
                return (v, Source::UserConfig);
            }
            return (self.default_value(id), Source::Default);
        }
        if let Some(local) = local {
            if let Some(v) = local.runtime.get(&id) {
                return (v, Source::Runtime);
            }
            if let Some(v) = local.project.get(&id) {
                return (
                    v,
                    Source::ProjectConfig(local.project_path.clone().unwrap_or_default()),
                );
            }
        }
        // As in Emacs: a mode hook's settings (`[language.NAME]`) beat the
        // mode's own (`setq-local`), which beat the init file's
        // `setq-default` (`[settings]`).
        if let Some(lang) = language
            && let Some(v) = self.user_language.get(lang).and_then(|m| m.get(&id))
        {
            return (v, Source::UserConfigLanguage(lang.to_string()));
        }
        if id == SettingId::IndentOffset
            && language == Some("python")
            && let Some(v) = local.and_then(|l| l.python_indent_offset.as_ref())
        {
            return (v, Source::LanguageDefault("python".into()));
        }
        if let Some(lang) = language
            && let Some(v) = self.language_defaults.get(lang).and_then(|m| m.get(&id))
        {
            return (v, Source::LanguageDefault(lang.to_string()));
        }
        if let Some(v) = self.user.get(&id) {
            return (v, Source::UserConfig);
        }
        (self.default_value(id), Source::Default)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn specs_line_up_with_ids() {
        for (i, id) in SettingId::ALL.iter().enumerate() {
            assert_eq!(*id as usize, i);
            let spec = id.spec();
            spec.kind
                .check(&(spec.default)())
                .unwrap_or_else(|e| panic!("{}: {e}", spec.name));
            assert_eq!(SettingId::from_name(spec.name), Some(*id));
        }
    }

    #[test]
    fn lookup_order() {
        let mut s = Settings::new(4);
        let mut local = LocalSettings::default();
        let id = SettingId::FillColumn;
        assert_eq!(s.lookup(id, Some(&local), None).0, &Value::Int(70));
        s.user.insert(id, Value::Int(72));
        assert_eq!(s.lookup(id, Some(&local), Some("go")).1, Source::UserConfig);
        s.user_language
            .entry("go".into())
            .or_default()
            .insert(id, Value::Int(100));
        assert_eq!(s.lookup(id, Some(&local), Some("go")).0, &Value::Int(100));
        local.project.insert(id, Value::Int(80));
        assert_eq!(s.lookup(id, Some(&local), Some("go")).0, &Value::Int(80));
        local.runtime.insert(id, Value::Int(60));
        assert_eq!(
            s.lookup(id, Some(&local), Some("go")),
            (&Value::Int(60), Source::Runtime)
        );
    }

    #[test]
    fn python_indent_guess_is_a_buffer_specific_language_default() {
        let mut settings = Settings::new(4);
        let mut local = LocalSettings {
            python_indent_offset: Some(Value::Int(2)),
            ..LocalSettings::default()
        };
        let id = SettingId::IndentOffset;
        let offset = |s: &Settings, l: &LocalSettings| {
            i64::from_value(s.lookup(id, Some(l), Some("python")).0)
        };
        assert_eq!(offset(&settings, &local), 2);
        assert_eq!(offset(&settings, &LocalSettings::default()), 4);
        assert_eq!(
            settings.lookup(id, Some(&local), Some("rust")).0,
            &Value::Int(4)
        );
        settings
            .user_language
            .entry("python".into())
            .or_default()
            .insert(id, Value::Int(6));
        assert_eq!(offset(&settings, &local), 6);
        local.project.insert(id, Value::Int(3));
        assert_eq!(offset(&settings, &local), 3);
        local.runtime.insert(id, Value::Int(8));
        assert_eq!(offset(&settings, &local), 8);
    }

    #[test]
    fn parses_values() {
        assert_eq!(Kind::Bool.parse("nil"), Ok(Value::Bool(false)));
        assert_eq!(Kind::Bool.parse("t"), Ok(Value::Bool(true)));
        assert_eq!(NAT.parse("12"), Ok(Value::Int(12)));
        assert!(NAT.parse("-1").is_err());
        assert_eq!(Kind::Str.parse("\"a\\nb\""), Ok(Value::Str("a\nb".into())));
        assert_eq!(
            Kind::StrList.parse("(\".o\" \"~\")"),
            Ok(Value::StrList(vec![".o".into(), "~".into()]))
        );
    }
}
