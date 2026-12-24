//! The noel text model (design §8): a rope with byte positions, markers,
//! Emacs's undo list, a change log, and file decoding.

mod file;
pub mod regex;
mod search;
mod text;
mod undo;

pub use file::{Decoded, Eol, FileFormat, decode, decode_owned, encode};
pub use regex::RegexError;
pub use ropey::{Rope, RopeSlice};
pub use search::{Match, Regex, RopeCursor, watch_quit};
pub use text::{
    ColumnUnit, Edit, Insertion, LspChange, LspChanges, MarkerId, Point, Text, TextError,
};
pub use undo::{
    UNDO_LIMIT, UNDO_STRONG_LIMIT, UndoEntry, UndoError, UndoFailure, UndoMark, UndoOutcome,
};
