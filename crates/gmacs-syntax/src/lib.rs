//! Tree-sitter support for gmacs (design §15): the language table and
//! detection, parsing, highlighting, indentation and the structure that
//! sexp, defun and comment commands use. It depends on `gmacs-text` only.

pub mod highlight;
pub mod indent;
pub mod language;
pub mod parse;
pub mod queries;
pub mod structure;

pub use highlight::{Span, face_for_capture, highlight};
pub use indent::{IndentOptions, Indentation, indent_line};
pub use language::{Detected, IndentStrategy, LANGUAGES, Lang, Language, detect};
pub use parse::{Notifier, SyntaxState, should_parse};
pub use queries::{
    HighlightQuery, highlight_query, reload_queries, set_query_dir, take_query_errors,
};
pub use structure::{Context, ParenMatch, ScanError, Structure};
