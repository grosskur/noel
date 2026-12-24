//! Which node kinds are strings, comments, interpolations and defuns.
//!
//! The answer is kept per language as a table indexed by kind id, as the
//! scanner asks for every token it passes.

use std::collections::HashMap;
use std::sync::OnceLock;

use tree_sitter::Node;

use crate::{LANGUAGES, Lang};

/// Named node kinds that are strings.
const STRINGS: &[&str] = &[
    "string",
    "string_literal",
    "multiline_string_literal",
    "raw_string_literal",
    "interpreted_string_literal",
    "rune_literal",
    "char_literal",
    "character_literal",
    "template_string",
    "template_literal_type",
    "regex",
    "system_lib_string",
    "raw_string",
    "ansi_c_string",
    "translated_string",
    "heredoc_body",
    "double_quote_scalar",
    "single_quote_scalar",
    "quoted_template",
    "heredoc_template",
    "quoted_key",
    "literal",
    // Dockerfiles.
    "double_quoted_string",
    "single_quoted_string",
    "json_string",
    "heredoc_block",
    // CSS and HTML.
    "string_value",
    "quoted_attribute_value",
    // Swift.
    "line_string_literal",
    "multi_line_string_literal",
    "regex_literal",
];

/// Named node kinds that are comments.
const COMMENTS: &[&str] = &[
    "comment",
    "line_comment",
    "block_comment",
    "multiline_comment",
    "html_comment",
];

/// Named node kinds that are code when inside a string: `${x}` in a
/// JavaScript template, `{x}` in a Python f-string, `$(cmd)` in a shell
/// string.
const INTERPOLATIONS: &[&str] = &[
    "template_substitution",
    "template_type",
    "interpolation",
    "interpolated_expression",
    "template_interpolation",
    "command_substitution",
    "process_substitution",
    "expansion",
    "simple_expansion",
    "arithmetic_expansion",
];

const STRING: u8 = 1;
const COMMENT: u8 = 2;
const INTERPOLATION: u8 = 4;
const DEFUN: u8 = 8;

pub(super) struct Kinds {
    flags: Vec<u8>,
}

impl Kinds {
    fn new(lang: Lang) -> Kinds {
        let language = lang.grammar();
        let defuns = lang.info().defuns;
        let flags = (0..language.node_kind_count())
            .map(|id| {
                let id = id as u16;
                let Some(name) = language
                    .node_kind_for_id(id)
                    .filter(|_| language.node_kind_is_named(id))
                else {
                    return 0;
                };
                let mut f = 0;
                // Keep Ruby's subshells distinct from shell commands.
                match (lang, name) {
                    (Lang::Sql, "marginalia") => f |= COMMENT,
                    (Lang::Hcl | Lang::Terraform, "string_lit") => f |= STRING,
                    (Lang::Ruby, "subshell" | "bare_string" | "delimited_symbol")
                    | (Lang::Elixir, "charlist" | "sigil")
                    | (Lang::Php, "encapsed_string" | "nowdoc" | "heredoc") => f |= STRING,
                    (Lang::Php, "variable_name") => f |= INTERPOLATION,
                    (
                        Lang::Nix,
                        "string_expression"
                        | "indented_string_expression"
                        | "path_expression"
                        | "hpath_expression"
                        | "spath_expression"
                        | "uri_expression",
                    )
                    | (Lang::Scala, "interpolated_string") => f |= STRING,
                    (Lang::Dart, "documentation_comment" | "documentation_block_comment") => {
                        f |= COMMENT
                    }
                    (
                        Lang::Xml,
                        "AttValue" | "PseudoAttValue" | "EntityValue" | "PubidLiteral"
                        | "SystemLiteral" | "CDSect" | "doctypedecl",
                    )
                    | (Lang::Astro, "attribute_backtick_string" | "doctype")
                    | (Lang::Typst, "raw_span" | "raw_blck")
                    | (Lang::Haskell, "char" | "quasiquote_body")
                    | (Lang::Ocaml | Lang::OcamlInterface, "quoted_string" | "character")
                    | (Lang::Clojure, "str_lit" | "char_lit" | "regex_lit")
                    | (Lang::Erlang, "char")
                    | (Lang::Fish, "double_quote_string" | "single_quote_string")
                    | (Lang::Nu, "val_string" | "val_interpolated")
                    | (Lang::Odin, "character")
                    | (
                        Lang::Rego,
                        "quoted_string" | "interpolated_string_double" | "interpolated_string_raw",
                    ) => f |= STRING,
                    (Lang::Nu, "expr_interpolated") | (Lang::Cue, "raw_interpolation") => {
                        f |= INTERPOLATION
                    }
                    (Lang::Xml, "Comment")
                    | (Lang::Scss, "js_comment")
                    | (Lang::Prisma, "developer_comment")
                    | (Lang::Latex, "comment_environment")
                    | (Lang::Haskell, "haddock")
                    | (Lang::Ocaml | Lang::OcamlInterface, "line_number_directive" | "directive")
                    | (Lang::Gleam, "module_comment" | "statement_comment") => f |= COMMENT,
                    _ => {}
                }
                // Zig's own names for a character and for a string of
                // `\\` lines; C's grammar has a `character` in each of
                // its character literals.
                if lang == Lang::Zig && matches!(name, "character" | "multiline_string") {
                    f |= STRING;
                }
                // sgml-mode gives the delimiters of a declaration
                // generic string syntax, so scan-lists skips it.
                if lang == Lang::Html && name == "doctype" {
                    f |= STRING;
                }
                // CMake's quoted and bracket arguments, and its bracket
                // comments.
                if lang == Lang::Cmake {
                    match name {
                        "quoted_argument" | "bracket_argument" => f |= STRING,
                        "bracket_comment" => f |= COMMENT,
                        _ => {}
                    }
                }
                // C#'s strings that start with `@` or `$`.
                if lang == Lang::CSharp
                    && matches!(
                        name,
                        "verbatim_string_literal" | "interpolated_string_expression"
                    )
                {
                    f |= STRING;
                }
                // What `#include <...>` names is no string to
                // the C and C++ syntax tables: a name between two
                // operators.
                if matches!(lang, Lang::C | Lang::Cpp) && name == "system_lib_string" {
                    return f;
                }
                for (list, flag) in [
                    (STRINGS, STRING),
                    (COMMENTS, COMMENT),
                    (INTERPOLATIONS, INTERPOLATION),
                    (defuns, DEFUN),
                ] {
                    if list.contains(&name) {
                        f |= flag;
                    }
                }
                // These modes inherit prog-mode's syntax table. The tree
                // highlights // comments, but character scans see symbols.
                if matches!(lang, Lang::GoWork | Lang::Proto) {
                    f &= !COMMENT;
                }
                // The HCL syntax table leaves template substitutions
                // inside the double-quoted text for editing commands.
                if matches!(lang, Lang::Hcl | Lang::Terraform) {
                    f &= !INTERPOLATION;
                }
                // The inherited table makes backquotes punctuation.
                if matches!(lang, Lang::Go | Lang::GoWork) && name == "raw_string_literal" {
                    f &= !STRING;
                }
                f
            })
            .collect();
        Kinds { flags }
    }

    /// The table for `lang`.
    pub(super) fn of(lang: Lang) -> &'static Kinds {
        static ALL: OnceLock<HashMap<Lang, Kinds>> = OnceLock::new();
        &ALL.get_or_init(|| {
            LANGUAGES
                .iter()
                .map(|l| (l.lang, Kinds::new(l.lang)))
                .collect()
        })[&lang]
    }

    fn has(&self, n: Node, flag: u8) -> bool {
        n.is_named()
            && self
                .flags
                .get(n.kind_id() as usize)
                .is_some_and(|f| f & flag != 0)
    }

    pub(super) fn string(&self, n: Node) -> bool {
        self.has(n, STRING)
    }

    pub(super) fn comment(&self, n: Node) -> bool {
        self.has(n, COMMENT)
    }

    /// A string or comment: scanned as a whole from outside.
    pub(super) fn atom(&self, n: Node) -> bool {
        self.has(n, STRING | COMMENT)
    }

    /// An interpolation inside a string: `$(cmd)` can be either.
    pub(super) fn interpolation(&self, n: Node) -> bool {
        if !self.has(n, INTERPOLATION) {
            return false;
        }
        let mut p = n.parent();
        while let Some(q) = p {
            if self.string(q) {
                return true;
            }
            p = q.parent();
        }
        false
    }

    pub(super) fn defun(&self, n: Node) -> bool {
        self.has(n, DEFUN)
    }
}
