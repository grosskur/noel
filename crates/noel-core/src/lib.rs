//! The noel editor: buffers, windows, keymaps, commands, the minibuffer and
//! redisplay. Nothing here depends on a terminal (design §7).

pub mod buffer;
pub mod color;
pub mod command;
pub mod commands;
pub mod compile;
pub mod completion;
pub mod config;
pub mod display;
pub mod echo;
pub mod editor;
pub mod face;
pub mod files;
pub mod format;
pub mod frontend;
pub mod grid;
pub mod isearch;
pub mod key;
pub mod keymap;
pub mod keymaps;
pub mod killring;
pub mod lsp;
pub mod minibuffer;
pub mod process;
pub mod project;
pub mod replace;
pub mod settings;
pub mod testing;
pub mod window;
pub(crate) mod worker;

pub use buffer::{Buffer, BufferId, BufferKind, Mode};
pub use command::{CmdError, CmdResult, PrefixArg};
pub use editor::{Editor, Options, Paths};
pub use frontend::{ColorDepth, Event, Frontend, Poll, Signal, TermCaps};
pub use grid::{Cell, Color, Grid, Style, UnderlineStyle};
pub use key::{Key, KeyCode, KeySeq, Mods, describe_keys, parse_key, parse_keys};
