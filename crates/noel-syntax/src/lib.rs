//! Tree-sitter support for noel (design §15): the language table and
//! detection, parsing, highlighting, indentation and the structure that
//! sexp, defun and comment commands use. It depends on `noel-text` only.

pub mod css_colors;
mod ctype;
pub mod highlight;
pub mod imenu;
pub mod indent;
mod items;
pub mod language;
mod layers;
pub mod markdown;
pub mod mhtml;
pub mod parse;
pub mod queries;
pub mod ranked;
mod sql_strings;
pub mod structure;
mod up;

pub use css_colors::{Swatch, color_swatches};
pub use highlight::{Ranged, Span, face_for_capture, highlight, overlay};
pub use indent::{
    Batch, CStyle, IndentOptions, Indentation, TagRelativeIndent, closed_block, electric,
    indent_line, indent_line_in_region, region_skips,
};
pub use language::{Detected, IndentStrategy, LANGUAGES, Lang, Language, detect};
pub use mhtml::{MhtmlLang, MhtmlTrees};
pub use parse::{Notifier, SyntaxState, should_parse};
pub use queries::{
    HighlightQuery, highlight_query, query_generation, reload_queries, set_query_dir,
    take_query_errors,
};
pub use structure::{Context, ParenMatch, ScanError, Structure, Things, things};
/// The parse trees and nodes `SyntaxState` keeps, for commands that walk
/// them, as markdown-ts-mode's do.
pub use tree_sitter::{Node, Tree};
