//! The command registry, prefix arguments and command errors (design
//! §11.1, §11.2, §11.7).

use std::collections::HashMap;
use std::fmt;

use crate::editor::Editor;

/// Behavior flags of a command.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub struct CmdFlags(u32);

impl CmdFlags {
    pub const NONE: CmdFlags = CmdFlags(0);
    /// A kill command: the next kill appends to this one's entry.
    pub const KILL: CmdFlags = CmdFlags(1);
    /// A yank command: `M-y` may follow.
    pub const YANK: CmdFlags = CmdFlags(1 << 1);
    /// Point motion. Shifted keys run it with shift selection (Emacs's `^`
    /// interactive code).
    pub const SHIFT_SELECT: CmdFlags = CmdFlags(1 << 2);
    /// Changes the buffer: fails up front in a read-only buffer (Emacs's
    /// `*` interactive code).
    pub const CHANGES: CmdFlags = CmdFlags(1 << 3);
    /// A prefix-argument command (`C-u`, `M-5`): it passes the argument to
    /// the next command and doesn't become `last-command`.
    pub const PREFIX: CmdFlags = CmdFlags(1 << 4);
    /// Keeps the region active even though it changes the buffer.
    pub const KEEP_REGION: CmdFlags = CmdFlags(1 << 5);
    /// Handles the read-only minibuffer prompt itself. A kill, for
    /// instance, can still save text even if it cannot delete it.
    pub const HANDLES_PROMPT: CmdFlags = CmdFlags(1 << 6);

    pub const fn union(self, o: CmdFlags) -> CmdFlags {
        CmdFlags(self.0 | o.0)
    }

    pub const fn contains(self, o: CmdFlags) -> bool {
        self.0 & o.0 == o.0
    }
}

impl std::ops::BitOr for CmdFlags {
    type Output = CmdFlags;
    fn bitor(self, o: CmdFlags) -> CmdFlags {
        self.union(o)
    }
}

impl fmt::Debug for CmdFlags {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "CmdFlags({:#x})", self.0)
    }
}

/// Emacs's raw prefix argument.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PrefixArg {
    /// No argument (`nil`).
    #[default]
    None,
    /// `C-u` typed n times: the value is 4^n (`(4)`, `(16)`).
    Raw(i64),
    /// `M--` or `C-u -` alone (`-`).
    Minus,
    /// A number (`C-u 5`, `M-5`, `M-- 3`).
    Num(i64),
}

impl PrefixArg {
    /// `prefix-numeric-value`.
    pub fn count(self) -> i64 {
        match self {
            PrefixArg::None => 1,
            PrefixArg::Raw(n) | PrefixArg::Num(n) => n,
            PrefixArg::Minus => -1,
        }
    }

    pub fn is_none(self) -> bool {
        self == PrefixArg::None
    }

    /// True for `C-u` with no number (`(consp arg)`).
    pub fn is_raw(self) -> bool {
        matches!(self, PrefixArg::Raw(_))
    }

    /// True for a numeric argument (`(numberp arg)`).
    pub fn is_num(self) -> bool {
        matches!(self, PrefixArg::Num(_))
    }

    /// How Emacs echoes the argument while it's being typed: `C-u`, `C-u 5`,
    /// `C-u -`.
    pub fn describe(self) -> String {
        match self {
            PrefixArg::None => String::new(),
            PrefixArg::Raw(n) => {
                let mut s = String::from("C-u");
                let mut v = n;
                while v > 4 {
                    s.push_str(" C-u");
                    v /= 4;
                }
                s
            }
            PrefixArg::Minus => "C-u -".to_string(),
            PrefixArg::Num(n) => format!("C-u {n}"),
        }
    }
}

/// Why a command stopped.
#[derive(Debug)]
pub enum CmdError {
    /// `C-g`.
    Quit,
    /// An error shown to the user in Emacs's words, e.g. "End of buffer".
    User(String),
    Internal(anyhow::Error),
}

impl CmdError {
    pub fn user(msg: impl Into<String>) -> CmdError {
        CmdError::User(msg.into())
    }
}

impl fmt::Display for CmdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CmdError::Quit => f.write_str("Quit"),
            CmdError::User(s) => f.write_str(s),
            CmdError::Internal(e) => write!(f, "{e:#}"),
        }
    }
}

impl From<anyhow::Error> for CmdError {
    fn from(e: anyhow::Error) -> CmdError {
        CmdError::Internal(e)
    }
}

impl From<std::io::Error> for CmdError {
    fn from(e: std::io::Error) -> CmdError {
        CmdError::Internal(e.into())
    }
}

pub type CmdResult = Result<(), CmdError>;

pub type CommandFn = fn(&mut Editor, PrefixArg) -> CmdResult;

pub struct CommandSpec {
    pub name: &'static str,
    /// The doc string; its first line is the summary.
    pub doc: &'static str,
    /// The argument list Emacs shows in `C-h f`, e.g. `&optional N`.
    pub args: &'static str,
    pub run: CommandFn,
    pub flags: CmdFlags,
}

/// Builds a [`CommandSpec`].
#[macro_export]
macro_rules! cmd {
    ($name:literal, $run:path, $flags:expr, $args:literal, $doc:literal) => {
        $crate::command::CommandSpec {
            name: $name,
            doc: $doc,
            args: $args,
            run: $run,
            flags: $flags,
        }
    };
}

/// Identifies a command in the registry.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct CommandId(pub u32);

#[derive(Default)]
pub struct Commands {
    specs: Vec<CommandSpec>,
    by_name: HashMap<&'static str, CommandId>,
    /// Aliases such as `qrr`, mapping to command names.
    pub aliases: HashMap<String, CommandId>,
}

impl Commands {
    pub fn register(&mut self, spec: CommandSpec) {
        let id = CommandId(self.specs.len() as u32);
        assert!(
            self.by_name.insert(spec.name, id).is_none(),
            "duplicate command {}",
            spec.name
        );
        self.specs.push(spec);
    }

    pub fn get(&self, id: CommandId) -> &CommandSpec {
        &self.specs[id.0 as usize]
    }

    /// Looks up a command or alias by name.
    pub fn lookup(&self, name: &str) -> Option<CommandId> {
        self.by_name
            .get(name)
            .copied()
            .or_else(|| self.aliases.get(name).copied())
    }

    /// Looks up a command that must exist (for built-in keymaps).
    #[track_caller]
    pub fn id(&self, name: &str) -> CommandId {
        match self.by_name.get(name) {
            Some(id) => *id,
            None => panic!("no command named {name}"),
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (CommandId, &CommandSpec)> {
        self.specs
            .iter()
            .enumerate()
            .map(|(i, s)| (CommandId(i as u32), s))
    }

    /// Command names and aliases, for `M-x` completion.
    pub fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.specs.iter().map(|s| s.name.to_string()).collect();
        v.extend(self.aliases.keys().cloned());
        v.sort();
        v
    }
}
