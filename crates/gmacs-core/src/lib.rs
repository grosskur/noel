//! The gmacs editor: buffers, windows, keymaps, commands, the minibuffer and
//! redisplay. Nothing here depends on a terminal (design §7).

pub mod frontend;
pub mod grid;
pub mod key;

pub use frontend::{ColorDepth, Event, Frontend, Poll, Signal, TermCaps};
pub use grid::{Cell, Color, Grid, Style, UnderlineStyle};
pub use key::{Key, KeyCode, KeySeq, Mods, describe_keys, parse_key, parse_keys};
