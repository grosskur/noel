//! Tree-sitter support for gmacs (design §15): the language table and
//! detection, parsing, highlighting, indentation and the structure that
//! sexp, defun and comment commands use. It depends on `gmacs-text` only.

pub mod language;

pub use language::{Detected, IndentStrategy, LANGUAGES, Lang, Language, detect};
