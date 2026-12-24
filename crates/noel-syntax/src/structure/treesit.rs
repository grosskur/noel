//! Structure motion as the oracle Emacs's tree-sitter modes have it
//! (design §15.6): sexps and lists are moved over by the syntax tree's
//! nodes of the language's kinds, falling back to the character scan of
//! the syntax-table modes where that stays among them, and defuns are
//! nodes too. Each language's kinds are noel's own, written against its
//! grammar to give the motion the oracle records.

use std::ops::Range;
use std::time::{Duration, Instant};

use tree_sitter::Node;

use super::{ParenMatch, ScanError, Structure};
use crate::{Lang, mhtml};

/// How many characters back from a closing bracket `blink-matching-paren`
/// looks for the opening one: Emacs's `blink-matching-paren-distance`.
const BLINK_MATCHING_PAREN_DISTANCE: usize = 102_400;

/// The kinds of nodes a language's motion goes by.
pub struct Things {
    /// Lists: what `C-M-f`, `C-M-n`, `C-M-u` and `C-M-d` move over, out
    /// of and into, and whose ends `show-paren-mode` matches.
    pub list: fn(Node) -> bool,
    /// Tokens after (or, going backward, before) which `C-M-f` always
    /// moves as the character scan does.
    pub sexp_default: fn(Node) -> bool,
    /// Defuns, for `C-M-a`, `C-M-e` and `C-M-h`.
    pub defun: fn(Node) -> bool,
    /// Whether `C-M-f` moves over lists too, or scans characters as in
    /// the syntax-table modes (yaml-ts-mode's).
    pub sexp_lists: bool,
    /// Whether a defun motion steps over a `;` after the defun, as
    /// c-ts-mode's does after `struct s { ... };`.
    pub defun_semicolon: bool,
    /// Whether the mode names only defuns, so that sexps, lists and
    /// parens are the character scan's throughout, as cmake-ts-mode's.
    pub defuns_only: bool,
    /// Sexps, where `C-M-f` moves over them rather than over lists, as
    /// python-ts-mode's does, and the text it scans by characters inside.
    pub sexp: Option<(Pred, Pred)>,
    /// Sentences, for `M-a` and `M-e` (`treesit-forward-sentence`), when
    /// the mode sets `forward-sentence-function` to it.
    pub sentence: Option<Pred>,
    /// Text nodes (comments, strings) inside which `M-a`/`M-e` fall back
    /// to plain-text sentence motion.
    pub text: Option<Pred>,
}

/// Result of [`Structure::ts_paren_match`].
pub(super) enum TsParen {
    Match(ParenMatch),
    Suppress,
    Fallback,
}

/// Whether a node is of a kind.
pub type Pred = fn(Node) -> bool;

fn never(_: Node) -> bool {
    false
}

fn kind_in(n: Node, kinds: &[&str]) -> bool {
    kinds.contains(&n.kind())
}

fn named_in(n: Node, kinds: &[&str]) -> bool {
    n.is_named() && kinds.contains(&n.kind())
}

const JSON: Things = Things {
    list: |n| kind_in(n, &["object", "array"]),
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
    defun: |n| kind_in(n, &["pair", "object"]),
    sentence: Some(|n| n.kind() == "pair"),
    text: None,
};

/// Whether `n` is bracketed: its first and last tokens are a matching
/// pair of `(` and `)`, `[` and `]`, or `{` and `}`.
fn bracketed(n: Node) -> bool {
    let count = n.child_count();
    if count < 2 {
        return false;
    }
    let (Some(first), Some(last)) = (n.child(0), n.child(count - 1)) else {
        return false;
    };
    matches!(
        (first.kind(), last.kind()),
        ("(", ")") | ("[", "]") | ("{", "}")
    )
}

const RUST: Things = Things {
    list: |n| {
        bracketed(n)
            || super::syntax::rust_generics(n)
            || kind_in(
                n,
                &[
                    "attribute_item",
                    "inner_attribute_item",
                    "bracketed_type",
                    "for_lifetimes",
                ],
            )
    },
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
    defun: |n| {
        kind_in(
            n,
            &["function_item", "struct_item", "enum_item", "impl_item"],
        )
    },
    sentence: None,
    text: None,
};

const GO: Things = Things {
    // A recovery node can have a closing token inside an unfinished
    // rune. Leave its brackets to the character scan.
    list: |n| !n.is_error() && bracketed(n),
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
    defun: |n| {
        kind_in(
            n,
            &[
                "function_declaration",
                "method_declaration",
                "type_declaration",
            ],
        )
    },
    sentence: Some(|n| {
        let k = n.kind();
        k.contains("declaration") || k.contains("statement")
    }),
    text: None,
};

/// TypeScript's and TSX's defuns: functions, classes, methods,
/// interfaces, namespaces, and declarations of a function.
fn ts_defun(n: Node) -> bool {
    match n.kind() {
        "function_declaration"
        | "class_declaration"
        | "method_definition"
        | "interface_declaration"
        | "internal_module" => true,
        "lexical_declaration" => {
            let mut c = n.walk();
            n.named_children(&mut c).any(|d| {
                d.kind() == "variable_declarator"
                    && d.child_by_field_name("value").is_some_and(|v| {
                        matches!(v.kind(), "arrow_function" | "function_expression")
                    })
            })
        }
        _ => false,
    }
}

/// The statements that are sentences in JavaScript and TypeScript both
/// (js-ts-mode's and typescript-ts-mode's lists).
const JS_SENTENCES: &[&str] = &[
    "break_statement",
    "continue_statement",
    "debugger_statement",
    "do_statement",
    "empty_statement",
    "expression_statement",
    "for_statement",
    "for_in_statement",
    "if_statement",
    "import_statement",
    "labeled_statement",
    "lexical_declaration",
    "return_statement",
    "switch_statement",
    "throw_statement",
    "try_statement",
    "variable_declaration",
    "while_statement",
    "with_statement",
];

/// JSX's part of a sentence list.
const JSX_SENTENCES: &[&str] = &[
    "jsx_opening_element",
    "jsx_attribute",
    "jsx_closing_element",
];

fn js_sentence(n: Node) -> bool {
    kind_in(n, JS_SENTENCES) || kind_in(n, JSX_SENTENCES) || n.kind() == "using_declaration"
}

fn ts_sentence(n: Node) -> bool {
    kind_in(n, JS_SENTENCES) || n.kind() == "property_signature"
}

fn tsx_sentence(n: Node) -> bool {
    ts_sentence(n) || kind_in(n, JSX_SENTENCES)
}

const TYPESCRIPT: Things = Things {
    // Not an interface's body, as typescript-ts-mode has it.
    list: |n| {
        (bracketed(n) && n.kind() != "interface_body")
            || n.kind() == "statement_block"
            || kind_in(
                n,
                &[
                    "regex",
                    "template_string",
                    "template_substitution",
                    "type_arguments",
                    "type_parameters",
                    "jsx_element",
                    "jsx_self_closing_element",
                ],
            )
    },
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
    defun: ts_defun,
    sentence: Some(ts_sentence),
    text: Some(|n| kind_in(n, &["comment", "template_string"])),
};

/// tsx-ts-mode's, whose sentences are JSX's tags and attributes too.
const TSX: Things = Things {
    // A trailing comment or recovery token can be a child after
    // the closing brace. The statement block is still a list.
    list: |n| n.kind() == "statement_block" || (TYPESCRIPT.list)(n),
    sentence: Some(tsx_sentence),
    ..TYPESCRIPT
};

const JAVASCRIPT: Things = Things {
    list: |n| {
        // Recovery can put trailing junk after the closing brace. The
        // entire block remains a list, including the trailing error.
        (!n.is_error() && bracketed(n))
            || kind_in(
                n,
                &[
                    "statement_block",
                    "regex",
                    "template_string",
                    "template_substitution",
                    "jsx_element",
                    "jsx_closing_element",
                    "jsx_self_closing_element",
                ],
            )
    },
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
    // Every declaration of a variable, not only a function's.
    defun: |n| {
        kind_in(
            n,
            &[
                "function_declaration",
                "class_declaration",
                "method_definition",
                "lexical_declaration",
                "variable_declaration",
            ],
        )
    },
    sentence: Some(js_sentence),
    text: Some(|n| kind_in(n, &["comment", "string_fragment"])),
};

const YAML: Things = Things {
    // Not a flow mapping, `{...}`.
    list: |n| kind_in(n, &["flow_sequence", "block_mapping_pair"]),
    sexp_default: never,
    sexp_lists: false,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
    defun: |n| n.kind() == "block_mapping_pair",
    sentence: Some(|n| n.kind().contains("block_mapping_pair")),
    text: None,
};

const TOML: Things = Things {
    // A table header alone can have matching brackets as its first and
    // last children. Only value containers are lists in toml-ts-mode.
    list: |n| kind_in(n, &["array", "inline_table"]),
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
    defun: |n| kind_in(n, &["table", "table_array_element", "inline_table"]),
    sentence: Some(|n| n.kind() == "pair"),
    text: Some(|n| n.kind() == "comment"),
};

const BASH: Things = Things {
    // Only interpolated strings are lists. A single-quoted pattern
    // is skipped when searching for the next group.
    list: |n| {
        kind_in(
            n,
            &[
                "arithmetic_expansion",
                "array",
                "brace_expression",
                "case_statement",
                "command_substitution",
                "compound_statement",
                "do_group",
                "expansion",
                "if_statement",
                "parenthesized_expression",
                "process_substitution",
                "string",
                "subshell",
                "test_command",
            ],
        )
    },
    // Between $ and its opening bracket the character scan can
    // cross the boundary of the expansion.
    sexp_default: |n| {
        matches!(n.kind(), "${" | "$(")
            && n.parent()
                .is_some_and(|p| matches!(p.kind(), "expansion" | "command_substitution"))
    },
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
    defun: |n| n.kind() == "function_definition",
    sentence: Some(|n| {
        kind_in(
            n,
            &[
                "command",
                "declaration_command",
                "redirected_statement",
                "unset_command",
                "variable_assignment",
            ],
        )
    }),
    text: Some(|n| kind_in(n, &["comment", "heredoc_body"])),
};

/// c-ts-mode's sentences, C's and C++'s both. Its regexps aren't
/// anchored, so `specifier` is every kind with that in its name, a
/// storage class's and a struct's alike.
fn c_sentence(n: Node) -> bool {
    kind_has(
        n,
        &[
            "preproc",
            "declaration",
            "specifier",
            "attributed_statement",
            "labeled_statement",
            "expression_statement",
            "if_statement",
            "switch_statement",
            "do_statement",
            "while_statement",
            "for_statement",
            "return_statement",
            "break_statement",
            "continue_statement",
            "goto_statement",
            "case_statement",
        ],
    )
}

/// c-ts-mode's text.
fn c_text(n: Node) -> bool {
    kind_has(n, &["comment", "raw_string_literal"])
}

/// Lists in c-ts-mode and c++-ts-mode: what brackets and angle brackets
/// enclose, strings from quote to quote, and the preprocessor's
/// conditionals from `#if` to `#endif`.
const C_FAMILY_LISTS: &[&str] = &[
    "preproc_params",
    "preproc_if",
    "preproc_ifdef",
    "attribute_declaration",
    "declaration_list",
    "parenthesized_declarator",
    "abstract_parenthesized_declarator",
    "compound_statement",
    "enumerator_list",
    "field_declaration_list",
    "parameter_list",
    "argument_list",
    "parenthesized_expression",
    "initializer_list",
    "subscript_designator",
    "subscript_range_designator",
    "string_literal",
    "system_lib_string",
    "template_parameter_list",
    "structured_binding_declarator",
    "template_argument_list",
    "condition_clause",
    "subscript_argument_list",
    "requirement_seq",
    "lambda_capture_specifier",
    "fold_expression",
];

/// Whether `n`'s kind has one of `texts` in its name, as c-ts-mode's
/// unanchored regexps match kinds.
fn kind_has(n: Node, texts: &[&str]) -> bool {
    texts.iter().any(|t| n.kind().contains(t))
}

/// Defuns in C and C++: functions, methods among them, typedefs,
/// namespaces and the preprocessor's definitions; a struct, an enum or a
/// union only outside any declaration, a namespace's or a class's list
/// of them included. A class isn't one: the mode's regexp for it matches
/// no kind.
fn c_family_defun(n: Node) -> bool {
    if matches!(
        n.kind(),
        "struct_specifier" | "enum_specifier" | "union_specifier"
    ) {
        let mut up = n.parent();
        while let Some(p) = up {
            if kind_has(
                p,
                &[
                    "function_definition",
                    "type_definition",
                    "struct_specifier",
                    "enum_specifier",
                    "union_specifier",
                    "declaration",
                ],
            ) {
                return false;
            }
            up = p.parent();
        }
        return true;
    }
    kind_has(
        n,
        &[
            "function_definition",
            "type_definition",
            "namespace_definition",
            "preproc_def",
            "preproc_function_def",
        ],
    )
}

const C_FAMILY: Things = Things {
    list: |n| kind_in(n, C_FAMILY_LISTS),
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: true,
    defuns_only: false,
    sexp: None,
    defun: c_family_defun,
    sentence: Some(c_sentence),
    text: Some(c_text),
};

const JAVA: Things = Things {
    list: |n| {
        kind_in(
            n,
            &[
                "inferred_parameters",
                "parenthesized_expression",
                "argument_list",
                "type_arguments",
                "switch_block",
                "record_pattern_body",
                "block",
                "resource_specification",
                "annotation_argument_list",
                "element_value_array_initializer",
                "module_body",
                "enum_body",
                "type_parameters",
                "class_body",
                "constructor_body",
                "annotation_type_body",
                "interface_body",
                "array_initializer",
                "formal_parameters",
            ],
        )
    },
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
    defun: |n| kind_in(n, crate::language::JAVA_DEFUNS),
    sentence: Some(|n| {
        kind_has(
            n,
            &[
                "statement",
                "local_variable_declaration",
                "field_declaration",
                "module_declaration",
                "package_declaration",
                "import_declaration",
            ],
        )
    }),
    text: Some(|n| kind_has(n, &["line_comment", "block_comment", "text_block"])),
};

const PYTHON: Things = Things {
    list: bracketed,
    sexp_default: never,
    sexp_lists: false,
    defun_semicolon: false,
    defuns_only: false,
    defun: |n| kind_in(n, &["function_definition", "class_definition"]),
    // Every node but brackets, commas, blocks and comments, keywords and
    // operators included; strings and comments are text.
    sexp: Some((
        |n| {
            !kind_in(
                n,
                &[
                    "(", ")", "[", "]", "{", "}", ",", "block", "comment", "module",
                ],
            )
        },
        |n| {
            kind_in(
                n,
                &[
                    "comment",
                    "string",
                    "string_content",
                    "string_start",
                    "string_end",
                ],
            )
        },
    )),
    sentence: Some(|n| n.kind().contains("statement") || n.kind().contains("clause")),
    text: Some(|n| kind_in(n, &["comment", "string", "string_content"])),
};

/// cmake-ts-mode names no lists or sexps, so its sexp and list motion
/// is the character scan's; its defuns are functions and macros.
const CMAKE: Things = Things {
    list: never,
    sexp_default: never,
    sexp_lists: false,
    defun_semicolon: false,
    defuns_only: true,
    sexp: None,
    defun: |n| kind_in(n, &["function_def", "macro_def"]),
    sentence: None,
    text: None,
};

/// protobuf-ts-mode also uses the syntax table for lists and sexps.
const PROTO: Things = Things {
    // The anonymous keyword has the same type as its declaration.
    // From inside that keyword, C-M-e stops just after the word.
    defun: |n| kind_in(n, &["message", "enum", "service", "rpc"]),
    ..CMAKE
};

/// csharp-ts-mode's lists: what brackets, braces and angle brackets
/// enclose, and an interpolated string.
const CSHARP_LISTS: &[&str] = &[
    "global_attribute",
    "attribute_argument_list",
    "attribute_list",
    "enum_member_declaration_list",
    "type_parameter_list",
    "declaration_list",
    "accessor_list",
    "bracketed_parameter_list",
    "parameter_list",
    "argument_list",
    "tuple_pattern",
    "block",
    "bracketed_argument_list",
    "type_argument_list",
    "array_rank_specifier",
    "function_pointer_type",
    "tuple_type",
    "switch_body",
    "catch_declaration",
    "catch_filter_clause",
    "parenthesized_pattern",
    "list_pattern",
    "positional_pattern_clause",
    "property_pattern_clause",
    "parenthesized_variable_designation",
    "interpolated_string_expression",
    "interpolation",
    "parenthesized_expression",
    "anonymous_object_creation_expression",
    "initializer_expression",
    "tuple_expression",
    "preproc_parenthesized_expression",
];

/// csharp-ts-mode's sentences: the directives and declarations that
/// end with `;`, a property, and the statements that hold no others.
const CSHARP_SENTENCES: &[&str] = &[
    "extern_alias_directive",
    "using_directive",
    "file_scoped_namespace_declaration",
    "enum_declaration",
    "delegate_declaration",
    "field_declaration",
    "event_declaration",
    "event_field_declaration",
    "indexer_declaration",
    "property_declaration",
    "break_statement",
    "continue_statement",
    "do_statement",
    "empty_statement",
    "expression_statement",
    "return_statement",
    "yield_statement",
    "throw_statement",
    "goto_statement",
    "local_declaration_statement",
];

/// csharp-ts-mode's things. Its regexp for a defun is `declaration`,
/// unanchored, so every kind with that in its name is one: a class and
/// a method, and a local variable's declaration and a list of
/// declarations too.
const CSHARP: Things = Things {
    list: |n| kind_in(n, CSHARP_LISTS),
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
    defun: |n| n.kind().contains("declaration"),
    sentence: Some(|n| kind_in(n, CSHARP_SENTENCES)),
    text: Some(|n| n.kind().contains("comment")),
};

/// lua-ts-mode's functions and loops, which are lists, sentences and
/// (the functions) defuns.
const LUA_FUNCTIONS: &[&str] = &["function_declaration", "function_definition"];
const LUA_LOOPS: &[&str] = &[
    "do_statement",
    "for_statement",
    "repeat_statement",
    "while_statement",
];

/// lua-ts-mode's things. Its lists are what `function`, a loop's
/// keyword or `if` opens and `end` closes, as well as what brackets
/// enclose; a call's argument that is a string or a table by itself is
/// one too. Its regexps aren't anchored, so an `elseif` is a sentence
/// as an `if` is, and a string's text is text as the string is.
const LUA: Things = Things {
    list: |n| {
        kind_in(n, LUA_FUNCTIONS)
            || kind_in(n, LUA_LOOPS)
            || kind_in(
                n,
                &[
                    "arguments",
                    "parameters",
                    "table_constructor",
                    "parenthesized_expression",
                    "if_statement",
                ],
            )
    },
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
    defun: |n| kind_in(n, LUA_FUNCTIONS),
    sentence: Some(|n| {
        kind_in(n, LUA_FUNCTIONS)
            || kind_in(n, LUA_LOOPS)
            || n.kind() == "comment"
            || kind_has(
                n,
                &[
                    "assignment_statement",
                    "field",
                    "function_call",
                    "if_statement",
                    "return_statement",
                    "variable_declaration",
                ],
            )
    }),
    text: Some(|n| n.kind() == "comment" || n.kind().contains("string")),
};

/// Zig's defuns: functions and tests, and the declarations of
/// containers, `const T = struct { ... };`.
fn zig_defun(n: Node) -> bool {
    match n.kind() {
        "function_declaration" | "test_declaration" => true,
        "variable_declaration" => {
            let mut c = n.walk();
            n.named_children(&mut c).any(|v| {
                kind_in(
                    v,
                    &[
                        "struct_declaration",
                        "enum_declaration",
                        "union_declaration",
                        "opaque_declaration",
                    ],
                )
            })
        }
        _ => false,
    }
}

/// CSS, as `css-ts-mode` moves over it: blocks, arguments and queries
/// are lists (`treesit-forward-sexp-list` takes over because `list` is
/// defined); rulesets and keyframe blocks are defuns; statements and
/// declarations are sentences; comments and strings are text.
const CSS: Things = Things {
    list: |n| {
        kind_in(
            n,
            &[
                "keyframe_block_list",
                "block",
                "pseudo_class_arguments",
                "pseudo_class_with_selector_arguments",
                "pseudo_class_nth_child_arguments",
                "pseudo_element_arguments",
                "feature_query",
                "parenthesized_query",
                "selector_query",
                "parenthesized_value",
                "grid_value",
                "arguments",
            ],
        )
    },
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
    defun: |n| kind_in(n, &["rule_set", "keyframe_block"]),
    sentence: Some(|n| {
        kind_in(
            n,
            &[
                "import_statement",
                "charset_statement",
                "namespace_statement",
                "postcss_statement",
                "at_rule",
                "declaration",
            ],
        )
    }),
    text: Some(|n| kind_in(n, &["comment", "string_value"])),
};

/// HTML, as `html-ts-mode` (and the HTML regions of `mhtml-ts-mode`) move
/// over it: doctypes, elements (`element`, `script_element`,
/// `style_element`) and comments are lists; elements are defuns; tag
/// names and attributes are sentences; comments and text are text.
const HTML: Things = Things {
    list: |n| kind_has(n, &["doctype", "element", "comment"]),
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
    defun: |n| n.kind().contains("element"),
    sentence: Some(|n| kind_in(n, &["tag_name", "attribute"])),
    // A damaged closing tag can leave a script or style as raw
    // text with no embedded parser. Sentence motion then uses prose.
    text: Some(|n| kind_in(n, &["comment", "text", "raw_text"])),
};

const TEMPLATE: Things = Things {
    list: |n| {
        (HTML.list)(n)
            || kind_has(n, &["directive", "_statement"])
            || kind_in(n, &["expression", "interpolation"])
    },
    defun: |n| (HTML.defun)(n) || n.kind().ends_with("_statement"),
    ..HTML
};

/// Zig has no mode in Emacs to follow: its lists are what brackets
/// enclose, as in rust-ts-mode and go-ts-mode.
const ZIG: Things = Things {
    list: bracketed,
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
    defun: zig_defun,
    sentence: None,
    text: None,
};

/// Kotlin has no built-in mode in Emacs to follow: its lists are
/// bracketed constructs, generic type lists, strings, and `${...}`
/// interpolations; its defuns are declarations; its sentences are
/// statements and declarations, with prose sentences in comments and
/// strings.
const KOTLIN: Things = Things {
    list: |n| {
        bracketed(n)
            || kind_in(
                n,
                &[
                    "type_parameters",
                    "type_arguments",
                    "string_literal",
                    "multiline_string_literal",
                ],
            )
            || (n.kind() == "interpolation" && n.child(0).is_some_and(|c| c.kind() == "${"))
    },
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
    defun: |n| {
        kind_in(
            n,
            &[
                "function_declaration",
                "class_declaration",
                "object_declaration",
                "companion_object",
                "secondary_constructor",
                "anonymous_initializer",
                "type_alias",
            ],
        )
    },
    sentence: Some(|n| {
        kind_in(
            n,
            &[
                "package_header",
                "import",
                "file_annotation",
                "class_declaration",
                "object_declaration",
                "companion_object",
                "function_declaration",
                "property_declaration",
                "type_alias",
                "secondary_constructor",
                "anonymous_initializer",
                "enum_entry",
                "assignment",
                "for_statement",
                "while_statement",
                "do_while_statement",
                "if_expression",
                "when_expression",
                "when_entry",
                "try_expression",
                "return_expression",
                "throw_expression",
                "call_expression",
            ],
        )
    }),
    text: Some(|n| {
        kind_in(
            n,
            &[
                "line_comment",
                "block_comment",
                "string_literal",
                "multiline_string_literal",
                "string_content",
            ],
        )
    }),
};

/// Whether `n` is a Swift generic angle-bracket list (`<...>`).
fn swift_angle_list(n: Node) -> bool {
    if !kind_in(n, &["type_parameters", "type_arguments"]) || n.child_count() < 2 {
        return false;
    }
    matches!(
        (
            n.child(0).map(|c| c.kind()),
            n.child(n.child_count() - 1).map(|c| c.kind())
        ),
        (Some("<"), Some(">"))
    )
}

/// Swift has no mode in Emacs to follow: its lists are what brackets
/// and generic angle brackets enclose, defuns are functions,
/// initializers, subscripts, types, extensions, protocols and macros,
/// sentences are declarations and statements, and comments and strings
/// are text.
const SWIFT: Things = Things {
    list: |n| bracketed(n) || swift_angle_list(n),
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
    defun: |n| {
        kind_in(
            n,
            &[
                "function_declaration",
                "protocol_function_declaration",
                "init_declaration",
                "deinit_declaration",
                "subscript_declaration",
                "class_declaration",
                "protocol_declaration",
                "macro_declaration",
            ],
        )
    },
    sentence: Some(|n| {
        kind_in(
            n,
            &[
                "import_declaration",
                "class_declaration",
                "protocol_declaration",
                "function_declaration",
                "protocol_function_declaration",
                "init_declaration",
                "deinit_declaration",
                "subscript_declaration",
                "property_declaration",
                "protocol_property_declaration",
                "typealias_declaration",
                "associatedtype_declaration",
                "macro_declaration",
                "operator_declaration",
                "precedence_group_declaration",
                "enum_entry",
                "if_statement",
                "guard_statement",
                "switch_statement",
                "for_statement",
                "while_statement",
                "repeat_while_statement",
                "do_statement",
                "control_transfer_statement",
                "discard_statement",
                "assignment",
                "directive",
            ],
        )
    }),
    text: Some(|n| {
        kind_in(
            n,
            &[
                "comment",
                "multiline_comment",
                "line_string_literal",
                "multi_line_string_literal",
                "raw_string_literal",
            ],
        )
    }),
};

const RUBY: Things = Things {
    // Anonymous keywords such as `class` have the same type name as
    // the construct they introduce. Only the latter is a list.
    list: |n| {
        n.is_named()
            && ((n.kind() == "argument_list" && n.child(0).is_some_and(|p| p.kind() == "("))
                || kind_in(
                    n,
                    &[
                        "method",
                        "singleton_method",
                        "method_parameters",
                        "parameters",
                        "parenthesized_statements",
                        "destructured_left_assignment",
                        "class",
                        "module",
                        "singleton_class",
                        "begin",
                        "begin_block",
                        "end_block",
                        "if",
                        "unless",
                        "do",
                        "case",
                        "case_match",
                        "do_block",
                        "block",
                        "block_parameters",
                        "string",
                        "delimited_symbol",
                        "heredoc_body",
                        "interpolation",
                        "regex",
                        "string_array",
                        "symbol_array",
                        "array",
                        "hash",
                        "array_pattern",
                        "hash_pattern",
                        "find_pattern",
                        "parenthesized_pattern",
                        "expression_reference_pattern",
                    ],
                ))
    },
    // Ruby moves between method bodies, including singleton methods.
    defun: |n| kind_in(n, &["method", "singleton_method"]),
    sentence: Some(|n| kind_in(n, &["assignment", "return", "call", "body_statement"])),
    text: Some(|n| kind_in(n, &["comment", "string_content", "heredoc_content"])),
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
};

const PHP: Things = Things {
    // A short array's brackets participate in the character scan,
    // but do not confine movement to the array's elements.
    list: |n| n.kind() != "array_creation_expression" && bracketed(n),
    defun: |n| kind_in(n, crate::language::PHP_DEFUNS),
    sentence: Some(|n| {
        n.kind().ends_with("_statement")
            || n.kind().ends_with("_declaration")
            || kind_in(n, &["declaration_list", "enum_declaration_list"])
    }),
    text: Some(|n| kind_in(n, &["comment", "text", "text_interpolation"])),
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
};

const ELIXIR: Things = Things {
    list: |n| {
        bracketed(n)
            || kind_in(
                n,
                &[
                    "do_block",
                    "anonymous_function",
                    "block",
                    "quoted_atom",
                    "quoted_keyword",
                    "map",
                    "bitstring",
                    "string",
                    "sigil",
                    "interpolation",
                ],
            )
    },
    // The call's target is checked against the buffer in defun_predicate.
    defun: |n| n.kind() == "call",
    sentence: Some(|n| n.kind() == "call"),
    text: Some(|n| kind_in(n, &["comment", "string", "sigil"])),
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: Some((
        |n| {
            !kind_in(
                n,
                &[
                    "source", "keywords", "comment", "(", ")", "[", "]", "{", "}", ",", "do", "end",
                ],
            )
        },
        |n| n.kind() == "comment",
    )),
};

const NIX: Things = Things {
    sentence: None,
    text: None,
    list: |n| bracketed(n) || n.kind() == "interpolation",
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
    defun: |n| kind_in(n, Lang::Nix.info().defuns),
};

const DART: Things = Things {
    list: |n| bracketed(n) || kind_in(n, &["type_parameters", "type_arguments"]),
    defun: |n| kind_in(n, Lang::Dart.info().defuns),
    ..NIX
};

const SCALA: Things = Things {
    defun: |n| kind_in(n, Lang::Scala.info().defuns),
    ..NIX
};

const XML: Things = Things {
    list: |n| {
        kind_in(
            n,
            &[
                "element",
                "doctypedecl",
                "Comment",
                "CDSect",
                "PI",
                "XMLDecl",
            ],
        )
    },
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
    defun: |n| n.kind() == "element",
    sentence: Some(|n| kind_in(n, &["Name", "Attribute"])),
    text: Some(|n| kind_in(n, &["Comment", "CharData"])),
};

const GRAPHQL: Things = Things {
    list: bracketed,
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
    defun: |n| kind_in(n, Lang::Graphql.info().defuns),
    sentence: Some(|n| {
        kind_in(
            n,
            &[
                "field_definition",
                "field",
                "input_value_definition",
                "enum_value_definition",
                "argument",
                "object_field",
            ],
        )
    }),
    text: Some(|n| kind_in(n, &["comment", "string_value", "description"])),
};

const SCSS: Things = Things {
    list: |n| {
        bracketed(n)
            || kind_in(
                n,
                &[
                    "keyframe_block_list",
                    "block",
                    "feature_query",
                    "parenthesized_query",
                    "selector_query",
                    "parenthesized_value",
                    "grid_value",
                    "arguments",
                    "parameters",
                    "map_value",
                    "list_value",
                    "interpolation",
                ],
            )
    },
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
    defun: |n| kind_in(n, Lang::Scss.info().defuns),
    sentence: Some(|n| {
        kind_in(
            n,
            &[
                "use_statement",
                "forward_statement",
                "import_statement",
                "charset_statement",
                "namespace_statement",
                "include_statement",
                "extend_statement",
                "return_statement",
                "debug_statement",
                "warn_statement",
                "error_statement",
                "postcss_statement",
                "at_rule",
                "declaration",
                "nested_declaration",
            ],
        )
    }),
    text: Some(|n| kind_in(n, &["comment", "js_comment", "string_value"])),
};

const ASTRO: Things = Things {
    list: |n| {
        n.is_named()
            && ((HTML.list)(n)
                || kind_in(
                    n,
                    &[
                        "frontmatter",
                        "html_interpolation",
                        "attribute_interpolation",
                    ],
                ))
    },
    defun: |n| (HTML.defun)(n) || n.kind() == "frontmatter",
    ..HTML
};

const PRISMA: Things = Things {
    list: bracketed,
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
    defun: |n| kind_in(n, Lang::Prisma.info().defuns),
    sentence: Some(|n| {
        kind_in(
            n,
            &[
                "column_declaration",
                "assignment_expression",
                "block_attribute_declaration",
                "enumeral",
            ],
        )
    }),
    text: Some(|n| kind_in(n, &["comment", "developer_comment", "string"])),
};

const LATEX: Things = Things {
    list: |n| {
        bracketed(n)
            || kind_in(
                n,
                &[
                    "generic_environment",
                    "math_environment",
                    "verbatim_environment",
                    "listing_environment",
                    "minted_environment",
                    "comment_environment",
                    "curly_group",
                    "brack_group",
                    "inline_formula",
                    "displayed_equation",
                    "math_delimiter",
                ],
            )
    },
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
    defun: |n| kind_in(n, Lang::Latex.info().defuns),
    sentence: Some(|n| {
        kind_in(
            n,
            &[
                "enum_item",
                "generic_command",
                "label_definition",
                "package_include",
                "class_include",
            ],
        )
    }),
    text: Some(|n| {
        kind_in(
            n,
            &[
                "line_comment",
                "block_comment",
                "comment_environment",
                "text",
            ],
        )
    }),
};

fn typst_defun(n: Node) -> bool {
    if !n.is_named() {
        return false;
    }
    match n.kind() {
        "section" | "heading" => true,
        "code" => n
            .named_child(0)
            .is_some_and(|c| kind_in(c, &["let", "show", "set"])),
        "let" | "show" | "set" => n.parent().is_none_or(|p| p.kind() != "code"),
        _ => false,
    }
}

const TYPST: Things = Things {
    list: |n| {
        bracketed(n)
            || kind_in(
                n,
                &["block", "content", "group", "math", "raw_blck", "raw_span"],
            )
    },
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
    defun: typst_defun,
    sentence: Some(|n| {
        n.is_named()
            && kind_in(
                n,
                &[
                    "let", "set", "show", "import", "include", "return", "branch", "for", "while",
                    "item", "term",
                ],
            )
    }),
    text: Some(|n| kind_in(n, &["comment", "string", "text", "blob"])),
};

const HASKELL: Things = Things {
    list: |n| bracketed(n) || named_in(n, &["quasiquote", "unboxed_tuple", "unboxed_sum"]),
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
    defun: |n| named_in(n, Lang::Haskell.info().defuns),
    sentence: Some(|n| {
        named_in(
            n,
            &[
                "bind",
                "function",
                "signature",
                "import",
                "match",
                "alternative",
            ],
        )
    }),
    text: Some(|n| named_in(n, &["comment", "haddock", "string"])),
};

const OCAML: Things = Things {
    list: |n| {
        bracketed(n)
            || named_in(
                n,
                &[
                    "structure",
                    "signature",
                    "object_expression",
                    "begin_expression",
                    "array_expression",
                    "array_pattern",
                    "attribute",
                    "item_attribute",
                    "floating_attribute",
                    "extension",
                    "item_extension",
                ],
            )
    },
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
    defun: |n| named_in(n, Lang::Ocaml.info().defuns),
    sentence: Some(|n| {
        named_in(
            n,
            &[
                "value_definition",
                "value_specification",
                "type_definition",
                "open_module",
                "include_module",
                "exception_definition",
                "let_binding",
                "match_case",
            ],
        )
    }),
    text: Some(|n| named_in(n, &["comment", "string", "quoted_string"])),
};

const CLOJURE: Things = Things {
    list: |n| {
        bracketed(n)
            || named_in(
                n,
                &[
                    "list_lit",
                    "vec_lit",
                    "map_lit",
                    "set_lit",
                    "anon_fn_lit",
                    "ns_map_lit",
                    "read_cond_lit",
                    "splicing_read_cond_lit",
                ],
            )
    },
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
    defun: |n| {
        n.is_named() && n.kind() == "list_lit" && n.parent().is_some_and(|p| p.kind() == "source")
    },
    sentence: None,
    text: Some(|n| named_in(n, &["comment", "str_lit"])),
};

const ERLANG: Things = Things {
    list: |n| {
        bracketed(n)
            || named_in(
                n,
                &[
                    "binary",
                    "case_expr",
                    "if_expr",
                    "try_expr",
                    "receive_expr",
                    "block_expr",
                    "anonymous_fun",
                ],
            )
    },
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
    defun: |n| named_in(n, Lang::Erlang.info().defuns),
    sentence: Some(|n| {
        named_in(
            n,
            &[
                "function_clause",
                "cr_clause",
                "if_clause",
                "catch_clause",
                "spec",
                "record_decl",
                "type_alias",
                "module_attribute",
                "export_attribute",
                "import_attribute",
            ],
        )
    }),
    text: Some(|n| named_in(n, &["comment", "string"])),
};

const GLEAM: Things = Things {
    list: |n| bracketed(n) || named_in(n, &["bit_string", "bit_string_pattern"]),
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
    defun: |n| named_in(n, Lang::Gleam.info().defuns),
    sentence: Some(|n| {
        named_in(
            n,
            &[
                "import",
                "let",
                "let_assert",
                "use",
                "case_clause",
                "constant",
            ],
        )
    }),
    text: Some(|n| {
        named_in(
            n,
            &["comment", "module_comment", "statement_comment", "string"],
        )
    }),
};

const FISH: Things = Things {
    list: |n| {
        bracketed(n)
            || named_in(
                n,
                &[
                    "function_definition",
                    "if_statement",
                    "for_statement",
                    "while_statement",
                    "switch_statement",
                    "begin_statement",
                    "command_substitution",
                    "brace_expansion",
                    "list_element_access",
                ],
            )
    },
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
    defun: |n| named_in(n, Lang::Fish.info().defuns),
    sentence: Some(|n| {
        named_in(
            n,
            &[
                "command",
                "pipeline",
                "conditional_execution",
                "return",
                "break",
                "continue",
            ],
        )
    }),
    text: Some(|n| {
        named_in(
            n,
            &["comment", "double_quote_string", "single_quote_string"],
        )
    }),
};

const NU: Things = Things {
    list: |n| {
        bracketed(n)
            || named_in(
                n,
                &[
                    "block",
                    "val_record",
                    "val_list",
                    "val_table",
                    "val_closure",
                    "val_binary",
                    "expr_parenthesized",
                    "expr_interpolated",
                ],
            )
    },
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
    defun: |n| named_in(n, Lang::Nu.info().defuns),
    sentence: Some(|n| {
        named_in(
            n,
            &[
                "pipeline",
                "command",
                "stmt_let",
                "stmt_mut",
                "stmt_const",
                "decl_use",
                "assignment",
                "match_arm",
            ],
        )
    }),
    text: Some(|n| named_in(n, &["comment", "val_string", "val_interpolated"])),
};

const ODIN: Things = Things {
    list: |n| bracketed(n) || named_in(n, &["block", "attributes"]),
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
    defun: |n| named_in(n, Lang::Odin.info().defuns),
    sentence: Some(|n| {
        named_in(
            n,
            &[
                "variable_declaration",
                "const_declaration",
                "assignment_statement",
                "return_statement",
                "defer_statement",
                "if_statement",
                "for_statement",
                "switch_statement",
                "when_statement",
                "import_declaration",
                "using_statement",
            ],
        )
    }),
    text: Some(|n| named_in(n, &["comment", "block_comment", "string"])),
};

const GLSL: Things = Things {
    list: |n| {
        bracketed(n)
            || named_in(
                n,
                &[
                    "compound_statement",
                    "field_declaration_list",
                    "enumerator_list",
                    "parameter_list",
                    "argument_list",
                    "initializer_list",
                    "parenthesized_expression",
                    "layout_qualifiers",
                ],
            )
    },
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: true,
    defuns_only: false,
    sexp: None,
    defun: |n| named_in(n, Lang::Glsl.info().defuns),
    sentence: Some(|n| {
        named_in(
            n,
            &[
                "declaration",
                "expression_statement",
                "return_statement",
                "if_statement",
                "for_statement",
                "while_statement",
                "do_statement",
                "switch_statement",
                "break_statement",
                "continue_statement",
            ],
        )
    }),
    text: Some(|n| named_in(n, &["comment", "string_literal"])),
};

const WGSL: Things = Things {
    list: |n| {
        bracketed(n)
            || named_in(
                n,
                &[
                    "compound_statement",
                    "struct_body",
                    "switch_body",
                    "param_list",
                    "argument_list",
                    "paren_expression",
                    "template_list",
                ],
            )
    },
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
    defun: |n| named_in(n, Lang::Wgsl.info().defuns),
    sentence: Some(|n| {
        named_in(
            n,
            &[
                "variable_or_value_statement",
                "assignment_statement",
                "return_statement",
                "func_call_statement",
                "if_statement",
                "for_statement",
                "while_statement",
                "loop_statement",
                "switch_statement",
                "discard_statement",
                "const_assert_statement",
            ],
        )
    }),
    text: Some(|n| named_in(n, &["line_comment", "block_comment"])),
};

const CUE: Things = Things {
    list: |n| {
        bracketed(n)
            || named_in(
                n,
                &[
                    "struct_lit",
                    "list_lit",
                    "parenthesized_expression",
                    "arguments",
                    "parameters",
                    "import_spec_list",
                    "interpolation",
                    "raw_interpolation",
                ],
            )
    },
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
    defun: |n| {
        n.is_named()
            && match n.kind() {
                "let_clause" | "function" => true,
                "field" => {
                    n.parent().is_some_and(|p| p.kind() == "source_file") || {
                        let mut c = n.walk();
                        n.named_children(&mut c).any(|ch| ch.kind() == "struct_lit")
                    }
                }
                _ => false,
            }
    },
    sentence: Some(|n| named_in(n, &["field", "let_clause", "comprehension", "import_spec"])),
    text: Some(|n| named_in(n, &["comment", "string"])),
};

const REGO: Things = Things {
    list: |n| {
        bracketed(n)
            || named_in(
                n,
                &[
                    "rule_body",
                    "array",
                    "array_compr",
                    "object",
                    "object_compr",
                    "set",
                    "set_compr",
                    "non_empty_set",
                    "expr_parens",
                    "fn_args",
                    "rule_args",
                    "interpolation",
                ],
            )
    },
    sexp_default: never,
    sexp_lists: true,
    defun_semicolon: false,
    defuns_only: false,
    sexp: None,
    defun: |n| named_in(n, Lang::Rego.info().defuns),
    sentence: Some(|n| {
        named_in(
            n,
            &["expr", "some_decl", "import", "package", "object_item"],
        )
    }),
    text: Some(|n| {
        named_in(
            n,
            &[
                "comment",
                "string",
                "quoted_string",
                "raw_string",
                "interpolated_string_double",
                "interpolated_string_raw",
            ],
        )
    }),
};

const HEEX: Things = Things {
    list: |n| {
        kind_in(
            n,
            &[
                "tag",
                "component",
                "slot",
                "doctype",
                "expression",
                "directive",
                "comment",
            ],
        )
    },
    defun: |n| kind_in(n, crate::language::HEEX_DEFUNS),
    sentence: Some(|n| kind_in(n, &["tag_name", "component_name", "attribute"])),
    sexp: Some((
        |n| {
            !kind_in(
                n,
                &[
                    "fragment", "comment", "<!--", "-->", "<%!--", "--%>", "<", ">", "</", "/>",
                    "<:", "</:", "{", "}", "<%", "<%=", "%>",
                ],
            )
        },
        |n| kind_in(n, &["text", "comment"]),
    )),
    ..HTML
};

impl Things {
    /// What `C-M-n`, `C-M-u` and `C-M-d` move by: sexps, in a mode that
    /// moves `C-M-f` over them, else lists; and its name in errors.
    fn motion(&self) -> (fn(Node) -> bool, &'static str) {
        match self.sexp {
            Some((sexp, _)) => (sexp, "No more sexp to move across"),
            None => (self.list, "No more list to move across"),
        }
    }
}

/// The kinds `lang`'s motion goes by, if it follows a tree-sitter mode.
pub fn things(lang: Option<Lang>) -> Option<&'static Things> {
    match lang? {
        Lang::Json => Some(&JSON),
        Lang::Rust => Some(&RUST),
        Lang::Go => Some(&GO),
        Lang::TypeScript => Some(&TYPESCRIPT),
        Lang::Tsx => Some(&TSX),
        Lang::JavaScript => Some(&JAVASCRIPT),
        Lang::Yaml => Some(&YAML),
        Lang::Toml => Some(&TOML),
        Lang::Bash => Some(&BASH),
        Lang::C | Lang::Cpp => Some(&C_FAMILY),
        Lang::Java => Some(&JAVA),
        Lang::Python => Some(&PYTHON),
        Lang::Zig => Some(&ZIG),
        Lang::Cmake => Some(&CMAKE),
        Lang::Proto => Some(&PROTO),
        Lang::Lua => Some(&LUA),
        Lang::CSharp => Some(&CSHARP),
        Lang::Css => Some(&CSS),
        Lang::Html | Lang::Mhtml => Some(&HTML),
        Lang::Erb | Lang::Vue | Lang::Svelte => Some(&TEMPLATE),
        Lang::Kotlin => Some(&KOTLIN),
        Lang::Ruby => Some(&RUBY),
        Lang::Php => Some(&PHP),
        Lang::Elixir => Some(&ELIXIR),
        Lang::Heex => Some(&HEEX),
        Lang::Nix => Some(&NIX),
        Lang::Dart => Some(&DART),
        Lang::Scala => Some(&SCALA),
        Lang::Xml => Some(&XML),
        Lang::Graphql => Some(&GRAPHQL),
        Lang::Scss => Some(&SCSS),
        Lang::Astro => Some(&ASTRO),
        Lang::Prisma => Some(&PRISMA),
        Lang::Latex => Some(&LATEX),
        Lang::Typst => Some(&TYPST),
        Lang::Haskell => Some(&HASKELL),
        Lang::Ocaml | Lang::OcamlInterface => Some(&OCAML),
        Lang::Clojure => Some(&CLOJURE),
        Lang::Erlang => Some(&ERLANG),
        Lang::Gleam => Some(&GLEAM),
        Lang::Fish => Some(&FISH),
        Lang::Nu => Some(&NU),
        Lang::Odin => Some(&ODIN),
        Lang::Glsl => Some(&GLSL),
        Lang::Wgsl => Some(&WGSL),
        Lang::Cue => Some(&CUE),
        Lang::Rego => Some(&REGO),
        Lang::Swift => Some(&SWIFT),
        _ => None,
    }
}

/// The first visible child ending after `pos`. Binary search wide
/// nodes by visible index. A byte seek in a hidden grammar node may
/// stop at a gap before the next visible sibling.
fn child_after(n: Node, pos: usize) -> Option<Node> {
    if pos >= n.end_byte() {
        return None;
    }
    if n.child_count() < 128 {
        return n.children(&mut n.walk()).find(|c| c.end_byte() > pos);
    }
    let (mut lo, mut hi) = (0, n.child_count());
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        if n.child(mid)?.end_byte() <= pos {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    n.child(lo)
}

/// The leaf at `pos`, named or not, as `treesit-node-at` finds it: the one
/// around or at `pos`, else the one ending at `pos`, else the next one.
pub fn node_at(root: Node, pos: usize) -> Node {
    let mut n = root;
    while n.child_count() > 0 {
        n = child_after(n, pos).unwrap_or_else(|| n.child(n.child_count() - 1).unwrap());
    }
    if n.start_byte() <= pos {
        return n;
    }
    match prev_leaf(n) {
        Some(p) if p.end_byte() == pos => p,
        _ => n,
    }
}

/// The node at `pos` exactly as `treesit-node-at` finds it, which isn't
/// always a leaf: going down from the root by the first child that ends
/// after `pos`, it stops at a node none of whose children does, as at a
/// directive's line break, which is no child of the directive's. The
/// tree's last leaf at its end, and the node ending at `pos` rather than
/// one that starts after it.
pub(super) fn cursor_at(root: Node, pos: usize) -> Node {
    let down = |pos: usize| {
        let mut n = root;
        while let Some(child) = child_after(n, pos) {
            n = child;
        }
        n
    };
    let n = down(pos);
    if n.id() == root.id() {
        let mut n = n;
        while let Some(c) = n.child(n.child_count().saturating_sub(1)) {
            n = c;
        }
        return n;
    }
    if n.start_byte() <= pos {
        return n;
    }
    let before = down(pos.saturating_sub(1));
    if before.end_byte() == pos { before } else { n }
}

/// A cursor at `node`, for walking on from it.
fn cursor_to<'t>(root: Node<'t>, node: Node<'t>) -> tree_sitter::TreeCursor<'t> {
    let mut down: Vec<Node> = crate::up::chain(root, node).collect();
    down.reverse();
    let mut c = root.walk();
    for want in down.iter().skip(1) {
        if !c.goto_first_child() {
            break;
        }
        while c.node().id() != want.id() {
            if !c.goto_next_sibling() {
                break;
            }
        }
    }
    c
}

/// Search descendants outside the point, visiting parents before
/// children so ties go to the outermost match. Long chains of unary
/// operators can have one level per byte. Keep that depth on the tree
/// cursor instead of the editor's call stack.
fn adjacent_thing<'t>(
    root: Node<'t>,
    pos: usize,
    forward: bool,
    pred: impl Fn(Node) -> bool,
) -> Option<Node<'t>> {
    let descend = |c: &mut tree_sitter::TreeCursor| {
        // Skip earlier siblings only when a seek actually lands in
        // the wide node. Include empty children at the boundary.
        if c.node().child_count() >= 128 {
            let seek = if forward {
                pos.checked_sub(1)
            } else {
                Some(pos)
            };
            if let Some(at) = seek
                && c.node().start_byte() < at
                && at < c.node().end_byte()
                && c.goto_first_child_for_byte(at).is_some()
            {
                return true;
            }
        }
        if forward {
            c.goto_first_child()
        } else {
            c.goto_last_child()
        }
    };
    let mut cursor = root.walk();
    if !descend(&mut cursor) {
        return None;
    }
    loop {
        let n = cursor.node();
        let (near, far) = if forward {
            (n.start_byte() >= pos, n.end_byte() > pos)
        } else {
            (n.end_byte() <= pos, n.start_byte() < pos)
        };
        if near && pred(n) {
            return Some(n);
        }
        if (near || far) && descend(&mut cursor) {
            continue;
        }
        loop {
            let moved = if forward {
                cursor.goto_next_sibling()
            } else {
                cursor.goto_previous_sibling()
            };
            if moved {
                break;
            }
            if !cursor.goto_parent() || cursor.node().id() == root.id() {
                return None;
            }
        }
    }
}

/// The next node from the cursor's that `pred` holds for, in the order
/// `treesit-search-forward` goes: a node after everything under it,
/// so on from a node to the first leaf of the sibling after it (the
/// last of the one before, going back), and from a last sibling up to
/// its parent. With `named`, only named nodes are siblings or found,
/// though the way down to a leaf goes by any. False when the tree ends.
fn search_on(
    c: &mut tree_sitter::TreeCursor,
    forward: bool,
    named: bool,
    pred: &dyn Fn(Node) -> bool,
) -> bool {
    let sibling = |c: &mut tree_sitter::TreeCursor| loop {
        let moved = if forward {
            c.goto_next_sibling()
        } else {
            c.goto_previous_sibling()
        };
        if !moved || !named || c.node().is_named() {
            return moved;
        }
    };
    let holds = |n: Node| (!named || n.is_named()) && pred(n);
    loop {
        while !sibling(c) {
            if !c.goto_parent() {
                return false;
            }
            if holds(c.node()) {
                return true;
            }
        }
        while if forward {
            c.goto_first_child()
        } else {
            c.goto_last_child()
        } {}
        if holds(c.node()) {
            return true;
        }
    }
}

/// The thing next to `pos`, before it with `prev`, as treesit's own
/// search finds it (`treesit-thing-prev` and `treesit-thing-next`): from
/// the node at `pos`, on to the first node wholly on that side, and from
/// there the highest thing around a node that is still on that side,
/// looking on through the things further that way. It isn't kept to
/// the thing `pos` is in, as [`Structure::thing_next`] is for motion.
fn sibling_thing<'t>(
    root: Node<'t>,
    pos: usize,
    pred: fn(Node) -> bool,
    prev: bool,
) -> Option<Node<'t>> {
    let on_side = |n: Node| {
        if prev {
            n.end_byte() <= pos
        } else {
            n.start_byte() >= pos
        }
    };
    let edge = |n: Node| {
        if prev { n.start_byte() } else { n.end_byte() }
    };
    let mut c = cursor_to(root, cursor_at(root, pos));
    while !on_side(c.node()) {
        // On to a node that starts before this one, or ends after it.
        let from = edge(c.node());
        loop {
            if !search_on(&mut c, !prev, false, &|_| true) {
                return None;
            }
            let at = edge(c.node());
            if (prev && at < from) || (!prev && at > from) {
                break;
            }
        }
    }
    while on_side(c.node()) {
        let top = crate::up::chain(root, c.node())
            .filter(|n| pred(*n) && on_side(*n))
            .last();
        if top.is_some() {
            return top;
        }
        if !search_on(&mut c, !prev, !prev, &|n| pred(n)) {
            return None;
        }
    }
    None
}

fn prev_leaf(n: Node) -> Option<Node> {
    let mut n = n;
    loop {
        if let Some(mut p) = n.prev_sibling() {
            while p.child_count() > 0 {
                p = p.child(p.child_count() - 1)?;
            }
            return Some(p);
        }
        n = n.parent()?;
    }
}

impl<'a> Structure<'a> {
    pub(super) fn things(&self) -> Option<(&'static Things, Node<'a>)> {
        if !self.treesit {
            return None;
        }
        Some((things(self.lang)?, self.tree?.root_node()))
    }

    /// All `(Things, root, Lang)` covering `pos + offset`, from most
    /// specific (embedded CSS/JS in `mhtml-ts-mode`) to least specific
    /// (host HTML). Passing `offset = -1` probes the byte just before
    /// `pos`, matching Emacs's `treesit--parser-overlay-offset = -1`.
    fn parsers_at(&self, pos: usize, offset: isize) -> Vec<(&'static Things, Node<'a>, Lang)> {
        if !self.treesit {
            return Vec::new();
        }
        let (Some(lang), Some(tree)) = (self.lang, self.tree) else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(2);
        // A do block can span several directives. Its Elixir tree
        // supplies siblings even across intervening HTML, while the
        // enclosing template still bounds list movement.
        if lang == Lang::Heex
            && let Some(m) = self.mhtml
            && let Some(elixir) = &m.elixir
            && let Some(at) = pos.checked_add_signed(offset)
            && let Some((_, node)) = mhtml::expression_at(lang, tree, Some(m), at)
            && node.kind() != "expression_value"
        {
            out.push((&ELIXIR, elixir.root_node(), Lang::Elixir));
        }
        if let Some(m) = self.mhtml
            && let Some(probe) = pos.checked_add_signed(offset)
            && let Some((l, tree)) = m.embedded_at(probe)
            && let Some(t) = things(Some(l))
        {
            // After a narrowed scan, even the guest's root can be
            // a sibling of the enclosing tag in a transposition.
            let tree = m
                .narrowed
                .as_ref()
                .filter(|(block, _)| block.contains(&probe))
                .map_or(tree, |(_, fragment)| fragment);
            out.push((t, tree.root_node(), l));
        }
        if let Some(t) = things(Some(lang)) {
            out.push((t, tree.root_node(), lang));
        }
        out
    }

    fn lang_at(&self, pos: usize, offset: isize) -> Option<Lang> {
        self.parsers_at(pos, offset).first().map(|&(_, _, l)| l)
    }

    /// In TSX a tag, its contents, and expressions in its braces all
    /// use JSX's comment delimiters. At a boundary the tree cursor
    /// decides which side point belongs to.
    pub fn jsx_comment_at(&self, pos: usize) -> bool {
        self.lang == Some(Lang::Tsx)
            && self.tree.is_some_and(|tree| {
                let root = tree.root_node();
                crate::up::ancestors(root, cursor_at(root, pos))
                    .any(|n| n.kind().starts_with("jsx_"))
            })
    }

    /// The contents of a YAML block scalar, excluding the line with
    /// its `|` or `>` indicator. The grammar leaves the body as a gap
    /// in the node, so a search for the nearest leaf would miss it.
    pub fn yaml_scalar_body(&self, pos: usize) -> Option<Range<usize>> {
        let node = cursor_at(self.tree?.root_node(), pos);
        if self.lang != Some(Lang::Yaml) || node.kind() != "block_scalar" {
            return None;
        }
        let t = self.text;
        let start = t.next_char_pos(t.eol(node.start_byte())).max(t.point_min());
        let end = node.end_byte().min(t.point_max());
        (start < end).then_some(start..end)
    }

    /// The kinds, for sexp, list and paren motion: none in a mode that
    /// names only defuns.
    fn list_things(&self) -> Option<(&'static Things, Node<'a>)> {
        self.things().filter(|(t, _)| !t.defuns_only)
    }

    /// Tree-sitter list motion commits point after each successful step.
    pub fn list_steps(&self) -> bool {
        self.list_things().is_some()
    }

    /// Whether `forward-sexp` here is treesit's own over lists, which
    /// takes a count a list at a time: one it can't finish leaves point
    /// where it got to, where the character scan moves all the way or
    /// not at all.
    pub fn sexp_steps(&self) -> bool {
        self.list_things()
            .is_some_and(|(t, _)| t.sexp.is_none() && t.sexp_lists)
    }

    /// The smallest node matching `pred` around `pos`: starting at or
    /// before it (strictly before, with `strict`), ending after it.
    fn thing_at(
        &self,
        root: Node<'a>,
        pos: usize,
        pred: impl Fn(Node) -> bool + Copy,
        strict: bool,
    ) -> Option<Node<'a>> {
        crate::up::chain(root, cursor_at(root, pos)).find(|node| {
            let r = node.byte_range();
            let starts = if strict {
                r.start < pos
            } else {
                r.start <= pos
            };
            pred(*node) && starts && pos < r.end
        })
    }

    /// The node whose things the next and previous ones are looked for
    /// among: the innermost thing that `pos` is strictly inside.
    fn container(
        &self,
        root: Node<'a>,
        pos: usize,
        pred: impl Fn(Node) -> bool + Copy,
    ) -> Node<'a> {
        self.thing_at(root, pos, pred, true).unwrap_or(root)
    }

    /// The first thing that starts at or after `pos`, the outermost of
    /// those starting there, within the innermost thing `pos` is in.
    fn thing_next(
        &self,
        root: Node<'a>,
        pos: usize,
        pred: impl Fn(Node) -> bool + Copy,
    ) -> Option<Node<'a>> {
        let parent = self.container(root, pos, pred);
        let next = adjacent_thing(parent, pos, true, pred)?;
        // In a broken Protobuf declaration a bare keyword can be
        // the very next token. From farther away the sibling search
        // visits only named declarations. The rest of a token we're
        // already inside (e.g. a comment) doesn't intervene.
        if self.lang == Some(Lang::Proto) && !next.is_named() && pos < next.start_byte() {
            let at = cursor_at(root, pos);
            let from = if at.start_byte() < pos {
                at.end_byte()
            } else {
                pos
            };
            if self
                .text
                .chars_from(from)
                .take_while(|&(p, _)| p < next.start_byte())
                .any(|(_, c)| !c.is_whitespace())
            {
                return adjacent_thing(parent, pos, true, |n| n.is_named() && pred(n));
            }
        }
        // The Elixir sibling search can start on an anonymous
        // operator, even across whitespace. From a comment opener
        // or within another token in an error it visits only named
        // siblings, skipping e.g. the |> before the following call.
        if self.lang == Some(Lang::Elixir)
            && !next.is_named()
            && pos < next.start_byte()
            && let Some((q, _)) = self
                .text
                .chars_from(pos)
                .take_while(|&(at, _)| at < next.start_byte())
                .find(|&(_, c)| !c.is_whitespace())
            && let start = cursor_at(root, q)
            && start.start_byte() == q
            && (start.kind() == "comment" || parent.is_error())
        {
            return adjacent_thing(parent, pos, true, |n| n.is_named() && pred(n));
        }
        Some(next)
    }

    /// The last thing that ends at or before `pos`, the outermost of those
    /// ending there, within the innermost thing `pos` is in.
    ///
    /// treesit looks for it from the node at `pos`, which has children
    /// where none of them reaches `pos`: at a directive's line break,
    /// which is no child of the directive's. It doesn't look among those
    /// children then: the node itself or what is around it if that ends
    /// at `pos`, else what is before the node, and nothing when the node
    /// is the thing `pos` is in.
    fn thing_prev(
        &self,
        root: Node<'a>,
        pos: usize,
        pred: impl Fn(Node) -> bool + Copy,
    ) -> Option<Node<'a>> {
        let container = self.container(root, pos, pred);
        let at = cursor_at(root, pos);
        if at.id() == root.id() || at.child_count() == 0 {
            return adjacent_thing(container, pos, false, pred);
        }
        let top = crate::up::chain(root, at)
            .take_while(|n| n.end_byte() <= pos)
            .filter(|n| pred(*n))
            .last();
        if top.is_some() || container.id() == at.id() {
            return top;
        }
        adjacent_thing(container, at.start_byte(), false, pred)
    }

    /// The error a motion gives when it can't leave `parent`, naming its
    /// last child going forward, its first going backward; none for a
    /// token, which has no children, and the motion stays where it is.
    fn no_more(&self, what: &'static str, parent: Node, forward: bool) -> Option<ScanError> {
        let child = if forward {
            parent.child(parent.child_count().checked_sub(1)?)
        } else {
            parent.child(0)
        }?;
        Some(self.scan_error(what, child.start_byte(), child.end_byte()))
    }

    /// One step of `forward-sexp` or `forward-list` over lists: where the
    /// character scan's step, `default`, goes if it stays among the lists
    /// around, else past the next list.
    fn list_step(
        &self,
        t: &Things,
        root: Node<'a>,
        pos: usize,
        forward: bool,
        default: Option<usize>,
        sexp: bool,
    ) -> Result<usize, ScanError> {
        let parsers = self.parsers_at(pos, if forward { 0 } else { -1 });
        let (_, what) = t.motion();
        let parent = parsers
            .iter()
            .find_map(|&(pt, proot, _)| self.thing_at(proot, pos, pt.motion().0, true));
        let mut sibling = parsers.iter().find_map(|&(pt, proot, _)| {
            let pred = pt.motion().0;
            if forward {
                self.thing_next(proot, pos, pred)
            } else {
                self.thing_prev(proot, pos, pred)
            }
        });
        // The missing identifier in an empty Python interpolation
        // can be approached from a gap, but is not a step in place.
        if self.lang == Some(Lang::Python)
            && sibling.is_some_and(|s| s.is_missing() && s.start_byte() == pos)
        {
            sibling = None;
        }
        if let (Some(p), Some(s)) = (parent, sibling)
            && !(p.start_byte() <= s.start_byte() && s.end_byte() <= p.end_byte())
        {
            sibling = None;
        }
        let default = default.filter(|&d| match self.lang {
            Some(Lang::Ruby) => self.ruby_scan_inside(root, pos, d, sexp),
            // With an unclosed Java comment the tree can resume at
            // a complete method. There is no character step into it.
            Some(Lang::Java) if root.has_error() && sexp && d > pos => !self
                .text
                .chars_from(pos)
                .take_while(|&(p, _)| p < d)
                .find(|&(_, c)| !c.is_whitespace())
                .is_some_and(|(p, c)| {
                    c == '/'
                        && self.text.starts_with_at(p, "/*")
                        && self.context_at(p) == super::Context::Code
                        && self.comment_at(p).is_none()
                }),
            // A character scan cannot cross an unmatched quote.
            // In the forward direction a bare opener can be a
            // separate token under an error node.
            Some(Lang::Bash) if root.has_error() && sexp => {
                if d < pos {
                    self.unclosed_quote(d..pos).is_none()
                } else {
                    self.unclosed_quote(pos..d)
                        .is_none_or(|q| node_at(root, q).parent().is_none_or(|n| !n.is_error()))
                }
            }
            _ => true,
        });
        if let Some(d) = default {
            let (lt, lroot) = parsers
                .first()
                .map_or((t, root), |&(pt, proot, _)| (pt, proot));
            let leaf = if forward {
                node_at(lroot, pos)
            } else {
                node_at(lroot, pos.saturating_sub(1))
            };
            if (sexp || self.lang == Some(Lang::Bash)) && (lt.sexp_default)(leaf) {
                return Ok(d);
            }
            let before_sibling = sibling.is_none_or(|s| {
                if forward {
                    d <= s.start_byte()
                } else {
                    d >= s.end_byte()
                }
            });
            let inside = parent.is_none_or(|p| {
                if forward {
                    d < p.end_byte()
                } else {
                    d > p.start_byte()
                }
            });
            if before_sibling && inside {
                return Ok(d);
            }
        }
        if let Some(s) = sibling {
            return Ok(if forward {
                s.end_byte()
            } else {
                s.start_byte()
            });
        }
        match parent {
            Some(p) => self.no_more(what, p, forward).map_or(Ok(pos), Err),
            None => Ok(pos),
        }
    }

    /// Ruby's character scan sees a hash as a line-comment opener,
    /// even inside a heredoc. A step crossing it or an unmatched quote
    /// leaves the motion to the tree's neighboring lists.
    fn ruby_scan_inside(&self, root: Node, pos: usize, dest: usize, sexp: bool) -> bool {
        let t = self.text;
        // The newline following a standalone heredoc terminator is
        // a string delimiter. Inside an expression its next argument
        // must remain reachable, e.g. to transpose it with the string.
        if dest > pos
            && pos > 0
            && let leaf = node_at(root, pos - 1)
            && leaf.kind() == "heredoc_end"
            && pos == leaf.end_byte()
            && leaf
                .parent()
                .and_then(|p| p.parent())
                .is_some_and(|p| matches!(p.kind(), "program" | "method" | "body_statement"))
        {
            return false;
        }
        if dest < pos
            && (sexp || root.has_error())
            && dest < t.bol(pos)
            && t.chars_from(t.bol(dest))
                .take_while(|&(i, _)| i < dest)
                .any(|(_, c)| c == '#')
        {
            return false;
        }
        if dest > pos && !sexp && self.context_at(pos) == super::Context::String {
            let stop = dest.min(t.eol(pos));
            if t.chars_from(pos)
                .take_while(|&(i, _)| i < stop)
                .any(|(_, c)| c == '#')
            {
                return false;
            }
        }
        if !root.has_error() {
            return true;
        }
        let token = if dest > pos {
            t.chars_from(pos)
                .take_while(|&(i, _)| i < dest)
                .find(|&(_, c)| !c.is_whitespace())
        } else {
            t.chars_before(pos)
                .take_while(|&(i, _)| i >= dest)
                .find(|&(_, c)| !c.is_whitespace())
        };
        if let Some((i, '"' | '\'' | '`')) = token {
            let leaf = node_at(root, i);
            return !leaf.parent().is_some_and(|p| p.is_error());
        }
        true
    }

    /// Parse the expression containing point at its original offsets.
    pub(super) fn template_value(&self, pos: usize) -> Option<(Lang, tree_sitter::Tree)> {
        let (lang, node) = mhtml::expression_at(self.lang?, self.tree?, self.mhtml, pos)?;
        if lang == Lang::Elixir && node.kind() != "expression_value" {
            let tree = match self.mhtml {
                Some(page) => page.elixir.clone()?,
                None => mhtml::heex_directives(self.tree?, self.text.rope())?,
            };
            return Some((lang, tree));
        }
        let mut parser = tree_sitter::Parser::new();
        parser.set_language(&lang.grammar()).ok()?;
        Some((
            lang,
            crate::layers::parse_local(self.layers, &mut parser, self.text, node)?,
        ))
    }

    /// `forward-sexp` (with `sexp`) or `forward-list` in a tree-sitter
    /// mode.
    pub(super) fn ts_forward(
        &self,
        pos: usize,
        n: i64,
        sexp: bool,
    ) -> Option<Result<usize, ScanError>> {
        let (t, root) = self.list_things()?;
        let probe = if self.lang == Some(Lang::Heex) && n == -1 {
            self.text.prev_char_pos(pos)
        } else {
            pos
        };
        if let Some((lang, tree)) = self.template_value(probe) {
            let root = tree.root_node();
            // At the first token, a backward step belongs to the
            // surrounding directive. List motion consults both trees
            // when the expression spans several directives.
            let shared = lang == Lang::Elixir && tree.included_ranges().len() > 1;
            if lang != Lang::Elixir
                || (shared && sexp && (n > 0 || pos > root.start_byte()))
                || (!shared && pos > root.start_byte())
            {
                return Structure::new(self.text, Some(&tree), Some(lang)).ts_forward(pos, n, sexp);
            }
        }
        if let (true, Some((pred, text))) = (sexp, t.sexp) {
            return Some(self.sexp_forward(root, pos, n, pred, text));
        }
        if sexp && !t.sexp_lists {
            return None;
        }
        // At the end of a narrowed tree the outermost list ending
        // here wins over the character scan (list_step). Follow only
        // the right edge, including lists with a missing closing token.
        if sexp && n == -1 && pos > 0 && pos == root.end_byte() && self.lang != Some(Lang::Mhtml) {
            let mut cursor = root.walk();
            let mut start = None;
            while cursor.goto_first_child_for_byte(pos - 1).is_some() {
                let child = cursor.node();
                if start.is_none() && (t.list)(child) {
                    start = Some(child.start_byte());
                }
            }
            if let Some(start) = start
                && !(t.sexp_default)(cursor.node())
            {
                return Some(Ok(start));
            }
        }
        let forward = n > 0;
        let mut p = pos;
        for _ in 0..n.unsigned_abs() {
            let step = n.signum();
            let default = if sexp {
                self.forward_sexp_default(p, step)
            } else {
                self.forward_list_default(p, step)
            };
            // Point can sit between the two characters of Ruby's
            // interpolation opener. The brace itself starts a list
            // and the preceding string text remains reachable.
            if self.lang == Some(Lang::Ruby) && p > 0 {
                let token = node_at(root, p);
                if self.text.starts_with_at(p - 1, "#{") && token.kind() == "#{" {
                    let motion = if sexp && !forward {
                        self.forward_sexp_default(p - 1, step).ok()
                    } else {
                        default.as_ref().ok().copied()
                    };
                    if let Some(q) = motion {
                        p = q;
                        continue;
                    }
                }
                if !forward
                    && sexp
                    && token.kind() == "heredoc_end"
                    && token.start_byte() < p
                    && p < token.end_byte()
                {
                    p = token.start_byte();
                    continue;
                }
            }
            p = match self.list_step(t, root, p, forward, default.ok(), sexp) {
                Ok(q) => q,
                Err(e) => return Some(Err(e)),
            };
        }
        Some(Ok(p))
    }

    /// Error recovery can insert an empty HEEx component name after
    /// `<`. Sentence and sexp motion can reach it, but a step from
    /// that position must continue to the next or previous thing.
    fn motion_predicate(&self, pos: usize, pred: Pred) -> impl Fn(Node) -> bool + Copy {
        let heex = self.lang == Some(Lang::Heex);
        move |n| (!heex || n.start_byte() != pos || n.end_byte() != pos) && pred(n)
    }

    /// `C-M-f` over sexps, as `treesit-forward-sexp` moves: in text, by
    /// the character scan; elsewhere `n` sexps at once or not at all,
    /// each to the end of the next sexp in the one around (or the start of
    /// the previous), or out to its end if there is none either way.
    fn sexp_forward(
        &self,
        root: Node<'a>,
        pos: usize,
        n: i64,
        pred: fn(Node) -> bool,
        text: fn(Node) -> bool,
    ) -> Result<usize, ScanError> {
        let leaf = node_at(root, pos);
        if leaf.start_byte() < pos && pos < leaf.end_byte() && text(leaf) {
            return self.forward_sexp_default(pos, n);
        }
        let forward = n > 0;
        let mut p = pos;
        for _ in 0..n.unsigned_abs() {
            let parent = self.thing_at(root, p, pred, true);
            let step_pred = self.motion_predicate(p, pred);
            let next = self.thing_next(root, p, step_pred);
            let prev = self.thing_prev(root, p, step_pred);
            let step = match (forward, next, prev) {
                (true, Some(x), _) => Some(x.end_byte()),
                (false, _, Some(x)) => Some(x.start_byte()),
                (true, None, None) => parent.map(|q| q.end_byte()),
                (false, None, None) => parent.map(|q| q.start_byte()),
                _ => None,
            };
            match step {
                Some(q) => p = q,
                None => {
                    return match self.thing_at(root, pos, pred, true) {
                        Some(q) => self
                            .no_more("No more sexp to move across", q, forward)
                            .map_or(Ok(pos), Err),
                        None => Ok(pos),
                    };
                }
            }
        }
        Ok(p)
    }

    /// The newline after a Ruby heredoc terminator closes the string.
    /// In the gap after it node_at can still find the terminator.
    fn ruby_heredoc_exit(&self, root: Node, pos: usize, inc: i64) -> Option<usize> {
        let leaf = node_at(root, pos.checked_sub(1)?);
        if leaf.kind() == "heredoc_end"
            && pos <= leaf.end_byte()
            && let Some(body) = leaf.parent().filter(|p| p.kind() == "heredoc_body")
        {
            if inc < 0 {
                return Some(body.start_byte());
            }
            return (pos == leaf.end_byte() && self.text.char_at(pos) == Some('\n'))
                .then_some(pos + 1);
        }
        // With no terminator, the parser appends an empty end token.
        if inc < 0
            && pos == self.text.len()
            && let Some(body) = crate::up::chain(root, leaf).find(|n| n.kind() == "heredoc_body")
            && let Some(end) = body.child(body.child_count().checked_sub(1)?)
            && end.kind() == "heredoc_end"
            && end.start_byte() == pos
        {
            return Some(body.start_byte());
        }
        None
    }

    /// `up-list` in a tree-sitter mode: where the character scan goes, if
    /// that stays in the list around, else to that list's edge.
    pub(super) fn ts_up_list(&self, pos: usize, n: i64) -> Option<Result<usize, ScanError>> {
        let (t, root) = self.list_things()?;
        let inc = n.signum();
        let mut p = pos;
        for _ in 0..n.unsigned_abs() {
            if let Some(body) = self.heredoc_ended_at(p)
                && (inc < 0 || self.shell_heredoc_closed(body))
            {
                p = self.out_of_string(body, inc);
                continue;
            }
            if self.lang == Some(Lang::Ruby)
                && let Some(out) = self.ruby_heredoc_exit(root, p, inc)
            {
                p = out;
                continue;
            }
            let probe = if self.lang == Some(Lang::Heex) && inc < 0 {
                self.text.prev_char_pos(p)
            } else {
                p
            };
            if let Some((lang, tree)) = self.template_value(probe)
                && p > tree.root_node().start_byte()
            {
                let inner = Structure::new(self.text, Some(&tree), Some(lang));
                let (things, root) = inner.list_things()?;
                if let Some(parent) = inner.thing_at(root, p, things.motion().0, true) {
                    p = if inc < 0 {
                        parent.start_byte()
                    } else {
                        parent.end_byte()
                    };
                    continue;
                }
            }
            // Elixir uses sexps for forward-list, but moves up and down
            // through bracket pairs and blocks.
            let default = if t.sexp.is_some() {
                None
            } else {
                self.up_list_default(p, inc).ok().filter(|&d| {
                    // Treat #{ as one token even when an unfinished
                    // interpolation leaves a bare brace in an error node.
                    // In Ruby the brace is a stop on the opener's line.
                    if inc < 0
                        && d > 0
                        && self.lang == Some(Lang::Ruby)
                        && self.text.bol(p) > d
                        && self.text.starts_with_at(d - 1, "#{")
                    {
                        return false;
                    }
                    !matches!(self.lang, Some(Lang::Mhtml | Lang::Php))
                        || self.lang_at(d, -1) == self.lang_at(p, -1)
                })
            };
            let parsers = self.parsers_at(p, -1);
            let parent = parsers.iter().find_map(|&(pt, proot, _)| {
                let pred = if self.lang == Some(Lang::Elixir) {
                    pt.list
                } else {
                    pt.motion().0
                };
                let mut cand = self.thing_at(proot, p, pred, false)?;
                if inc < 0 && cand.start_byte() == p {
                    cand = crate::up::ancestors(proot, cand)
                        .find(|x| pred(*x) && x.start_byte() != p)?;
                } else if inc > 0 && cand.end_byte() == p {
                    cand = crate::up::ancestors(proot, cand)
                        .find(|x| pred(*x) && x.end_byte() != p)?;
                }
                Some(cand)
            });
            // The page's raw_text is one character-scan unit. A
            // quoted value in the embedded language, or an attribute
            // broken across parser errors, can be a closer enclosing
            // expression than either parser's first list.
            if inc < 0
                && self.lang == Some(Lang::Mhtml)
                && let Some(quote) = if let Some(sub) = self.sub_at(p) {
                    sub.literal_at(p).and_then(|(kind, range)| {
                        (kind == super::Context::String && range.start < p).then_some(range.start)
                    })
                } else {
                    self.syntax_quote(p)
                }
                && parent.is_none_or(|q| q.start_byte() < quote)
                && default.is_none_or(|d| d < quote)
            {
                p = quote;
                continue;
            }
            if inc < 0
                && matches!(
                    self.lang,
                    Some(Lang::Ruby | Lang::TypeScript | Lang::Tsx | Lang::CSharp)
                )
                && self.tree?.root_node().has_error()
                && let Some(quote) = self.open_quote_on_line(
                    p,
                    if self.lang == Some(Lang::CSharp) {
                        "\"'"
                    } else {
                        "\"'\u{60}"
                    },
                )
                && parent.is_none_or(|q| q.start_byte() < quote)
                && default.is_none_or(|d| d < quote)
            {
                p = quote;
                continue;
            }
            // After the apparent end of a class inside a broken
            // comment, the class itself still encloses point.
            if inc < 0
                && self.lang == Some(Lang::Java)
                && default.is_none()
                && parent.is_none()
                && let Some(at) = self.unfinished_block_comment(p)
                && let Ok(q) = self.up_list_default(at, inc)
            {
                p = q;
                continue;
            }
            // A malformed JSX closing tag can leave an unterminated
            // regexp. Its opening slash still has string syntax after
            // the parser inserts a missing delimiter at the newline.
            if inc < 0
                && self.lang == Some(Lang::Tsx)
                && root.has_error()
                && parent.is_none()
                && default.is_none()
                && let Some(regex) = self.thing_prev(root, p, |n| n.kind() == "regex")
                && let Some(end) = regex.child(regex.child_count().saturating_sub(1))
                && end.kind() == "/"
                && end.is_missing()
            {
                p = regex.start_byte();
                continue;
            }
            // JavaScript's character scan pairs backticks across
            // substitutions and line breaks. A quoted argument parsed
            // inside that span is still template text to the scan.
            // Keep a nearer enclosing list, including the substitution.
            let default = if inc < 0
                && self.lang == Some(Lang::JavaScript)
                && let Some(start) = if root.has_error() {
                    Some(self.text.point_min())
                } else {
                    crate::up::chain(root, node_at(root, p))
                        .filter(|n| {
                            n.kind() == "template_string" && n.start_byte() < p && p < n.end_byte()
                        })
                        .last()
                        .map(|n| n.start_byte())
                } {
                let quote = self.unclosed_quote(self.floor.max(start)..p);
                default
                    .filter(|&d| !matches!(self.text.char_at(d), Some('"' | '\'' | '`')))
                    .max(quote)
            } else {
                default
            };
            // A string may still be open after a line break.
            // A closer enclosing bracket wins, and a new HTML range
            // ends the PHP context altogether.
            if inc < 0
                && matches!(
                    self.lang,
                    Some(Lang::Php | Lang::Bash | Lang::Ruby | Lang::TypeScript)
                )
                && self.sub_at(p.saturating_sub(1)).is_none()
                && root.has_error()
                && let Some(q) = self.unclosed_quote(self.floor..p)
                && parent.is_none_or(|n| n.start_byte() < q)
                && default.is_none_or(|d| {
                    d < q
                        || (self.lang == Some(Lang::Bash)
                            && node_at(root, d).kind() == "string_content"
                            && !matches!(self.text.char_at(d), Some('(' | '[' | '{')))
                })
            {
                p = q;
                continue;
            }
            let within = |d: usize| {
                // An incomplete closing tag can look like a second
                // unpaired < to the character scanner. It does not
                // enclose subsequent siblings of the broken tag.
                if inc < 0
                    && self.lang == Some(Lang::Mhtml)
                    && self.text.starts_with_at(d, "</")
                    && parent.is_some_and(|q| q.start_byte() < d && q.has_error())
                    && let Some(tree) = self.tree
                    && crate::up::chain(tree.root_node(), node_at(tree.root_node(), d))
                        .any(|node| node.is_error())
                {
                    return false;
                }
                parent.is_none_or(|q| {
                    if inc > 0 {
                        d <= q.end_byte()
                    } else {
                        d >= q.start_byte()
                    }
                })
            };
            p = match (default, parent) {
                (Some(d), _) if within(d) => d,
                (_, Some(q)) if inc > 0 => q.end_byte(),
                (_, Some(q)) => q.start_byte(),
                _ => return Some(Err(ScanError::user("At top level", p))),
            };
        }
        Some(Ok(p))
    }

    /// `treesit-forward-sentence` (`M-e` / `M-a`) for tree-sitter modes
    /// that name sentences: `n` of them forward, or back to their starts,
    /// nested as defuns are, and the buffer's end or its start when
    /// there aren't that many. `None` when the mode's sentences are
    /// prose, or the leaf at `pos`, as `treesit-node-at` finds it, is
    /// text (a comment, a heredoc), whose sentences are prose too.
    pub fn forward_sentence(&self, pos: usize, n: i64) -> Option<usize> {
        if self.lang == Some(Lang::Heex)
            && let Some((Lang::Elixir, tree)) = self.template_value(pos)
            && let Some(q) =
                Structure::new(self.text, Some(&tree), Some(Lang::Elixir)).forward_sentence(pos, n)
            && tree.root_node().start_byte() <= q
            && q <= tree.root_node().end_byte()
        {
            return Some(q);
        }
        let forward = n > 0;
        let mut p = pos;
        let mut scan = |pred: Pred, root| {
            for _ in 0..n.unsigned_abs() {
                let step_pred = self.motion_predicate(p, pred);
                p = self.thing_step(step_pred, root, p, forward, forward, false)?;
            }
            Some(p)
        };
        let edge = if forward { self.text.len() } else { 0 };
        // Dockerfile defines only sentences. Its sexps and defuns
        // still use the character scanner, even with a syntax tree.
        if self.treesit && self.lang == Some(Lang::Dockerfile) {
            return scan(|n| n.kind().contains("instruction"), self.tree?.root_node())
                .or(Some(edge));
        }
        let parsers = self.parsers_at(pos, 0);
        let &(t0, root0, _) = parsers.first()?;
        t0.sentence?;
        if let Some(text) = t0.text
            && let leaf = cursor_at(root0, pos)
            && text(leaf)
            // A PHPDoc parser is active in documentation comments.
            // Sentence motion falls through to the enclosing statement.
            && !(self.lang == Some(Lang::Php)
                && leaf.kind() == "comment" && leaf.byte_range().contains(&pos)
                && self.text.starts_with_at(leaf.start_byte(), "/**"))
        {
            return None;
        }
        for (pt, proot, _) in parsers {
            if let Some(pred) = pt.sentence
                && let Some(end) = scan(pred, proot)
            {
                return Some(end);
            }
        }
        // After exhausting the sentences, stop at the nearest
        // embedded language boundary in the direction of travel.
        if self.lang == Some(Lang::Mhtml)
            && let Some(page) = self.mhtml
        {
            let ranges = page.js_ranges.iter().chain(&page.css_ranges);
            return Some(if forward {
                ranges
                    .map(|r| if pos < r.start { r.start } else { r.end })
                    .filter(|&q| pos < q)
                    .min()
                    .unwrap_or(edge)
            } else {
                ranges
                    .map(|r| if pos > r.end { r.end } else { r.start })
                    .filter(|&q| q < pos)
                    .max()
                    .unwrap_or(edge)
            });
        }
        // A directive can be the first thing in a template. Before
        // the first HTML sentence, stop at its embedded language.
        if !forward
            && self.lang == Some(Lang::Heex)
            && let Some(elixir) = self.mhtml.and_then(|m| m.elixir.as_ref())
            && let Some(r) = elixir
                .included_ranges()
                .into_iter()
                .rev()
                .find(|r| r.end_byte < pos)
        {
            return Some(r.end_byte);
        }
        // With no further PHP statement, stop at the edge of this
        // PHP range before continuing in the HTML parser.
        if self.lang == Some(Lang::Php)
            && let Some(page) = self.mhtml
        {
            let ranges = &page.html_ranges;
            let i = ranges.partition_point(|r| r.end <= pos);
            if let Some(r) = ranges.get(i).filter(|r| r.contains(&pos)) {
                return Some(if forward { r.end } else { r.start });
            }
            return Some(if forward {
                ranges.get(i).map_or(edge, |r| r.start)
            } else {
                ranges[..i]
                    .last()
                    .filter(|r| r.end < pos)
                    .map_or(edge, |r| r.end)
            });
        }
        Some(edge)
    }

    /// `down-list` in a tree-sitter mode: where the character scan goes,
    /// unless that passes the first bracket of the next list.
    pub(super) fn ts_down_list(&self, pos: usize, n: i64) -> Option<Result<usize, ScanError>> {
        let (t, _) = self.list_things()?;
        let what = if self.lang == Some(Lang::Heex) {
            t.motion().1
        } else {
            "No more list to move across"
        };
        let forward = n > 0;
        let mut p = pos;
        for _ in 0..n.unsigned_abs() {
            // A backward step inside a keyword can still reach the
            // preceding list. Past it, the enclosing do block is a wall.
            let elixir_block = self.lang == Some(Lang::Elixir)
                && self.tree.is_some_and(|tree| {
                    let at = node_at(tree.root_node(), p);
                    !(matches!(at.kind(), "do" | "end") && at.start_byte() < p && p < at.end_byte())
                });
            let default = if t.sexp.is_some() && (self.lang != Some(Lang::Elixir) || elixir_block) {
                None
            } else {
                self.down_list_default(p, n.signum())
            };
            if let Some((lang, tree)) = self.template_value(p) {
                let inner = Structure::new(self.text, Some(&tree), Some(lang));
                let root = tree.root_node();
                if lang != Lang::Elixir {
                    if let Some(Ok(next)) = inner.ts_down_list(p, n.signum())
                        && (root.start_byte()..=root.end_byte()).contains(&next)
                    {
                        p = next;
                        continue;
                    }
                } else if forward
                    && let Some(first) =
                        sibling_thing(root, p, ELIXIR.motion().0, false).and_then(|v| v.child(0))
                {
                    p = first.end_byte();
                    continue;
                } else if let Some(parent) = inner.thing_at(root, p, ELIXIR.motion().0, true) {
                    if let Some(e) = inner.no_more(what, parent, forward) {
                        return Some(Err(e));
                    }
                    continue;
                }
            }
            let parsers = self.parsers_at(p, if forward { 0 } else { -1 });
            // The list next to point as treesit's own search finds it,
            // which from inside a list's keyword (`wh|ile`) is one
            // outside that list.
            let sibling = parsers.iter().find_map(|&(pt, proot, lang)| {
                if lang == Lang::Heex {
                    // Text is itself a sexp. From inside it, down-list
                    // can still enter the following closing tag.
                    if forward {
                        sibling_thing(proot, p, pt.motion().0, false)
                    } else {
                        let at = if p > 0 && self.text.starts_with_at(p - 1, "</") {
                            p - 1
                        } else {
                            p
                        };
                        self.thing_prev(proot, at, pt.motion().0)
                    }
                } else if elixir_block {
                    if forward {
                        self.thing_next(proot, p, pt.list)
                    } else {
                        self.thing_prev(proot, p, pt.list)
                    }
                } else {
                    sibling_thing(proot, p, pt.list, !forward)
                }
            });
            let child = sibling.and_then(|s| {
                if forward {
                    s.child(0)
                } else {
                    s.child(s.child_count().saturating_sub(1))
                }
            });
            let before_child = |d: usize| {
                child.is_none_or(|c| {
                    if forward {
                        d <= c.start_byte()
                    } else {
                        d >= c.end_byte()
                    }
                })
            };
            p = match (default, child) {
                (Some(d), _) if before_child(d) => d,
                (_, Some(c)) if forward => c.end_byte(),
                (_, Some(c)) => c.start_byte(),
                _ => match parsers.iter().find_map(|&(pt, proot, lang)| {
                    let pred = if lang == Lang::Heex {
                        pt.motion().0
                    } else {
                        pt.list
                    };
                    self.thing_at(proot, p, pred, true)
                }) {
                    Some(q) => match self.no_more(what, q, forward) {
                        Some(e) => return Some(Err(e)),
                        None => p,
                    },
                    None => p,
                },
            };
        }
        Some(Ok(p))
    }

    /// `show-paren-mode` in a tree-sitter mode: point at the start of a
    /// list or at its end, from the leaf at point or else the one before.
    /// `TsParen::Fallback` when neither, and the character scan is to say;
    /// `TsParen::Suppress` when `html-ts-mode--show-paren-data` drops an
    /// unbalanced HTML tag match.
    pub(super) fn ts_paren_match(&self, pos: usize) -> TsParen {
        let Some((_, _)) = self.list_things() else {
            return TsParen::Fallback;
        };
        let check = |offset: isize, probe: usize| -> Option<TsParen> {
            for (t, root, plang) in self.parsers_at(pos, offset) {
                let leaf = node_at(root, probe);
                let Some(list) =
                    crate::up::ancestors(root, leaf).find(|x| (t.list)(*x) && x.child_count() > 1)
                else {
                    continue;
                };
                let (Some(first), Some(last)) = (list.child(0), list.child(list.child_count() - 1))
                else {
                    continue;
                };
                // Its ends are tokens, as brackets are, not the key and value
                // of a YAML pair.
                if plang == Lang::Yaml && (first.is_named() || last.is_named()) {
                    continue;
                }
                let (first, last) = (first.byte_range(), last.byte_range());
                let (here, there) = if pos == first.start {
                    (first, last)
                } else if pos == last.end {
                    (last, first)
                } else {
                    continue;
                };
                // `html-ts-mode--show-paren-data`: drop unbalanced tags whose
                // opening `<` does not pair with a closing `</`.
                if self.lang == Some(Lang::Html) {
                    let pos1 = here.start.min(there.start);
                    let pos2 = here.start.max(there.start);
                    if node_at(root, pos1).kind() == "<" && node_at(root, pos2).kind() != "</" {
                        return Some(TsParen::Suppress);
                    }
                }
                return Some(TsParen::Match(ParenMatch {
                    here,
                    there: Some(there),
                    mismatch: false,
                }));
            }
            None
        };
        if let Some(res) = check(0, pos) {
            return res;
        }
        if pos > 0
            && let Some(res) = check(-1, pos - 1)
        {
            return res;
        }
        TsParen::Fallback
    }

    /// Where `blink-matching-paren`'s search from `pos` stops: Emacs
    /// narrows the buffer to the `blink-matching-paren-distance`
    /// characters before point.
    fn blink_limit(&self, pos: usize) -> usize {
        let chars = self.text.char_index(pos);
        self.text
            .pos_of_char_index(chars.saturating_sub(BLINK_MATCHING_PAREN_DISTANCE))
    }

    /// For `blink-matching-paren` in a tree-sitter mode: the text from
    /// `lo` up to `pos` and its tree alone, which is what Emacs parses,
    /// having narrowed the buffer to it. `None` when that is the whole
    /// text, whose tree is there already, or the parse runs out of time.
    fn ts_prefix(
        &self,
        lo: usize,
        pos: usize,
        expired: &impl Fn() -> bool,
        retry: Option<Instant>,
    ) -> Option<tree_sitter::Tree> {
        self.list_things()?;
        if lo >= pos || (lo == 0 && pos >= self.text.len()) {
            return None;
        }
        // For time-limited feedback in large files, try our usual
        // fallback first if the declaration already contains the
        // delimiter. Avoid walking all preceding declarations.
        if retry.is_some()
            && self.text.len() >= 64 << 10
            && pos - lo > 4 << 10
            && matches!(
                self.lang,
                Some(Lang::Go | Lang::Rust | Lang::Tsx | Lang::TypeScript | Lang::JavaScript)
            )
            && let Some(tree) = self.tree
        {
            let item = crate::parse::enclosing_item(tree, pos);
            if item.start > lo && item.start < pos && item.end >= pos {
                return crate::parse::parse_range(
                    self.lang?,
                    self.text,
                    item.start..pos,
                    self.tree,
                    expired,
                );
            }
        }
        // Cutting through a token at the left edge can force error
        // recovery even in a small file. Reserve time to retry from
        // the enclosing declaration within the same foreground budget.
        crate::parse::parse_range(self.lang?, self.text, lo..pos, self.tree, || {
            expired() || retry.is_some_and(|t| Instant::now() >= t)
        })
        .or_else(|| {
            if expired() {
                return None;
            }
            let start = crate::parse::enclosing_item(self.tree?, pos).start;
            if start <= lo || start >= pos {
                return None;
            }
            crate::parse::parse_range(self.lang?, self.text, start..pos, None, expired)
        })
    }

    fn defun_predicate(&self, lang: Lang, t: &Things) -> impl Fn(Node) -> bool + Copy {
        move |n| {
            (t.defun)(n)
                && (lang != Lang::Elixir || crate::language::elixir_definition(self.text, n))
                // The top-level tactic skips nested definitions, even
                // where an edit makes a C block look like a function.
                // An intervening error node alone does not disqualify it.
                && (!matches!(lang, Lang::Yaml | Lang::C) || self.tree.is_some_and(|tree| {
                    !crate::up::ancestors(tree.root_node(), n).any(t.defun)
                }))
        }
    }

    /// In a tree-sitter mode, the innermost defun around `pos`, which
    /// `M-q` reindents (`treesit-defun-at-point`); `None` outside one.
    /// `None` too in other modes.
    pub fn defun_at(&self, pos: usize) -> Option<Range<usize>> {
        if self.lang == Some(Lang::C) {
            let (t, root) = self.things()?;
            return self
                .thing_at(root, pos, t.defun, false)
                .map(|n| n.byte_range());
        }
        self.defun_at_for_motion(pos)
    }

    /// The containing defun using the mode's navigation rules. In C,
    /// `C-c C-q` reindents the outer function even inside a nested one.
    pub fn defun_at_for_motion(&self, pos: usize) -> Option<Range<usize>> {
        self.parsers_at(pos, 0)
            .into_iter()
            .find_map(|(t, root, l)| self.thing_at(root, pos, self.defun_predicate(l, t), false))
            .map(|n| n.byte_range())
    }

    /// The local parser sees the description in a PHPDoc comment
    /// as a single named node, even when it spans several words.
    fn phpdoc_at(&self, pos: usize) -> Option<tree_sitter::Tree> {
        if !self.treesit || self.lang != Some(Lang::Php) {
            return None;
        }
        let comment = self.own_comment_at(pos)?;
        if !self.text.starts_with_at(comment.start_byte(), "/**") {
            return None;
        }
        let mut parser = tree_sitter::Parser::new();
        parser
            .set_language(&tree_sitter_phpdoc::LANGUAGE.into())
            .ok()?;
        crate::layers::parse_local(self.layers, &mut parser, self.text, comment)
    }

    /// What `C-M-t` transposes in a tree-sitter mode, as
    /// `treesit-transpose-sexps` finds it: going `n` named nodes forward
    /// (or back), the far end of the last and the near end of the first,
    /// as `transpose-subr` takes them. `None` when there aren't that many,
    /// or in other modes, and the character scan's sexps are used. The
    /// nodes are the ones treesit's search for a thing next to a
    /// position comes to ([`sibling_thing`]), which from inside a name or
    /// a comment are the ones around it, however far up the tree.
    pub fn transpose_sexp_ends(&self, pos: usize, n: i64) -> Option<(usize, usize)> {
        let named: fn(Node) -> bool = |n| n.is_named();
        let mut p = pos;
        let mut first = None;
        for _ in 0..n.unsigned_abs().max(1) {
            // PHP and MHTML use the parser at point in both directions,
            // even just after the end of an embedded range.
            let offset = if n < 0 && !matches!(self.lang, Some(Lang::Php | Lang::Mhtml)) {
                -1
            } else {
                0
            };
            // A mode can transpose named siblings even when it
            // leaves forward-sexp and list motion to character syntax.
            let embedded;
            let doc;
            let expression;
            let sibling = if self.treesit
                && matches!(
                    self.lang,
                    Some(Lang::Dockerfile | Lang::GoMod | Lang::GoWork | Lang::Markdown)
                ) {
                let block = self.tree?;
                // Markdown tries each local parser, including its
                // named root at the start of a range, before falling
                // back to the surrounding block tree.
                embedded = if self.lang == Some(Lang::Markdown) {
                    crate::markdown::local_trees_at(self.layers, block, self.text, p)
                } else {
                    Vec::new()
                };
                embedded
                    .iter()
                    .map(|tree| tree.root_node())
                    .chain([block.root_node()])
                    .find_map(|root| sibling_thing(root, p, named, n < 0))
            } else {
                doc = self.phpdoc_at(p);
                expression = (self.lang == Some(Lang::Heex))
                    .then(|| self.template_value(p.checked_add_signed(offset)?))
                    .flatten();
                expression
                    .iter()
                    .map(|(_, t)| t)
                    .chain(doc.iter())
                    .map(|tree| tree.root_node())
                    .chain(
                        self.parsers_at(p, offset)
                            .into_iter()
                            .map(|(_, root, _)| root),
                    )
                    .find_map(|root| sibling_thing(root, p, named, n < 0))
            }?;
            let (near, far) = if n > 0 {
                (sibling.start_byte(), sibling.end_byte())
            } else {
                (sibling.end_byte(), sibling.start_byte())
            };
            first.get_or_insert(near);
            p = far;
        }
        Some((p, first?))
    }

    /// `blink-matching-paren`'s search: [`Structure::matching_open`], but
    /// no further back than `blink-matching-paren-distance` characters,
    /// and in a tree-sitter mode over the text from there to `pos`
    /// alone, which Emacs narrows the buffer to, and its tree. So a
    /// closing bracket typed before the brackets after it are can match
    /// the opening one of a list that doesn't end yet, and what the
    /// search costs doesn't grow with the text before point: only that
    /// much of it is parsed or scanned for each bracket typed.
    pub fn blink_open(&self, pos: usize) -> Option<ParenMatch> {
        self.blink(pos, || false, None)
    }

    /// Stop optional feedback on quit or if prefix parsing exhausts its budget.
    pub fn blink_open_until(&self, pos: usize, quit: impl Fn() -> bool) -> Option<ParenMatch> {
        // On a short prefix a single scheduling delay can otherwise
        // suppress the warning even after parsing has finished. Charge
        // the thread's own work and give the full slice to that parse.
        // Keep the wall-clock deadline and retry for large prefixes.
        if let Some(expired) = crate::parse::short_parse_timeout(pos, Duration::from_millis(2)) {
            return self.blink(pos, || quit() || expired(), None);
        }
        let start = Instant::now();
        let deadline = start + Duration::from_millis(2);
        self.blink(
            pos,
            || quit() || Instant::now() >= deadline,
            Some(start + Duration::from_millis(1)),
        )
    }

    fn blink(
        &self,
        pos: usize,
        expired: impl Fn() -> bool,
        retry: Option<Instant>,
    ) -> Option<ParenMatch> {
        if expired() {
            return None;
        }
        let lo = self.blink_limit(pos);
        // A declaration is a string in the complete HTML tree. While
        // typing before its closing >, the prefix has a bare < instead.
        if self.lang == Some(Lang::Html)
            && matches!(self.text.char_before(pos), Some(')' | ']' | '}'))
            && let Some(tree) = self.tree
            && let Some(decl) =
                crate::up::chain(tree.root_node(), node_at(tree.root_node(), pos - 1))
                    .find(|n| n.kind() == "doctype")
            && decl.start_byte() >= lo
        {
            let start = decl.start_byte();
            return Some(ParenMatch {
                here: pos - 1..pos,
                there: Some(start..start + 1),
                mismatch: true,
            });
        }
        let narrowed = Structure { floor: lo, ..*self };
        let Some(tree) = self.ts_prefix(lo, pos, &expired, retry) else {
            return if expired() {
                None
            } else {
                narrowed.matching_open(pos)
            };
        };
        // A script or style element cut off at point extends up to it.
        let embedded = self
            .lang
            .filter(|l| l.is_page())
            .and_then(|l| mhtml::parse_page(l, &tree, self.text.rope(), None, &expired));
        if expired() {
            return None;
        }
        let mut result = Structure {
            tree: Some(&tree),
            mhtml: embedded.as_ref(),
            ..narrowed
        }
        .matching_open(pos)?;
        // Cutting off Rust type arguments before their > can make
        // the prefix parse lose the < and fall back to a group that
        // already closed, e.g. the parameters before a return type.
        // Keep a real enclosing parenthesis or brace when one exists.
        if self.lang == Some(Lang::Rust)
            && !result.mismatch
            && let Some(full) = self.tree
            && let Some(open) = result.there.as_ref()
            && let Some(group) = node_at(full.root_node(), open.start).parent()
            && group.end_byte() < pos
            && let Some(error) = node_at(full.root_node(), pos - 1)
                .parent()
                .filter(Node::is_error)
            && let Some(angles) =
                crate::up::ancestors(full.root_node(), error).find(|n| (RUST.list)(*n))
            && super::syntax::rust_generics(angles)
            && angles.start_byte() >= group.end_byte()
        {
            result.there = Some(angles.start_byte()..angles.start_byte() + 1);
            result.mismatch = true;
        }
        Some(result)
    }

    /// One step of navigation over `pred` things, Emacs's nested tactic:
    /// `end_side` is the end (`true`) or the start that the step goes to.
    fn thing_step(
        &self,
        pred: impl Fn(Node) -> bool + Copy,
        root: Node<'a>,
        pos: usize,
        forward: bool,
        end_side: bool,
        recursing: bool,
    ) -> Option<usize> {
        let parent = self.thing_at(root, pos, pred, true);
        let prev = self.thing_prev(root, pos, pred);
        let next = self.thing_next(root, pos, pred);
        match (forward, end_side) {
            (true, false) => {
                let at_next = next.is_some_and(|n| n.start_byte() == pos) && !recursing;
                if at_next || (next.is_none() && parent.is_some()) {
                    let from = next.or(parent)?.end_byte();
                    return self.thing_step(pred, root, from, true, false, true);
                }
                next.map(|n| n.start_byte())
            }
            (false, true) => {
                let at_prev = prev.is_some_and(|p| p.end_byte() == pos) && !recursing;
                if at_prev || (prev.is_none() && parent.is_some()) {
                    let from = prev.or(parent)?.start_byte();
                    return self.thing_step(pred, root, from, false, true, true);
                }
                prev.map(|p| p.end_byte())
            }
            (true, true) => next.or(parent).map(|n| n.end_byte()),
            (false, false) => prev.or(parent).map(|p| p.start_byte()),
        }
    }

    fn navigate_defuns(&self, pos: usize, n: i64, end_side: bool) -> Option<usize> {
        self.things()?;
        let mut p = pos;
        for (t, root, lang) in self.parsers_at(pos, 0) {
            let mut ok = true;
            for _ in 0..n.unsigned_abs() {
                match self.thing_step(
                    self.defun_predicate(lang, t),
                    root,
                    p,
                    n > 0,
                    end_side,
                    false,
                ) {
                    Some(q) => p = q,
                    None => {
                        ok = false;
                        break;
                    }
                }
            }
            if ok {
                return Some(p);
            }
        }
        None
    }

    /// After a defun motion, Emacs's `treesit-default-defun-skipper`: to
    /// the next line if only blanks follow on this one, else to the line's
    /// start if only blanks precede.
    fn defun_skip(&self, p: usize) -> usize {
        let text = self.text;
        let eol = text.eol(p);
        let bol = text.bol(p);
        let blank = |r: Range<usize>| text.slice_string(r).chars().all(|c| c == ' ' || c == '\t');
        if p != bol && blank(p..eol) && eol < text.len() {
            return eol + 1;
        }
        if blank(bol..p) {
            return bol;
        }
        p
    }

    /// `treesit-beginning-of-defun` or `treesit-end-of-defun` (`end`),
    /// `None` if it fails.
    fn ts_defun_raw(&self, pos: usize, n: i64, end: bool) -> Option<usize> {
        let (t, _) = self.things()?;
        let n = if end && n == 0 { 1 } else { n };
        let steps = if end { n } else { -n };
        let semicolon = |p: usize| {
            if t.defun_semicolon && self.text.char_at(p) == Some(';') {
                p + 1
            } else {
                p
            }
        };
        let go = |k: i64| {
            self.navigate_defuns(pos, k, end)
                .map(|p| self.defun_skip(semicolon(p)))
        };
        match go(steps)? {
            p if p == pos => go(steps + steps.signum()),
            p => Some(p),
        }
    }

    /// Lisp's `beginning-of-defun` (the tree-sitter one, then to the
    /// line's start), and up over the comment lines right above, as
    /// `beginning-of-defun-comments` goes: from `pos`'s line if there's
    /// no defun before.
    fn bod_comments(&self, pos: usize) -> usize {
        let p = self.ts_defun_raw(pos, 1, false).unwrap_or(pos);
        self.comment_head(self.text.bol(p))
    }

    /// The defun `mark-defun` starts from in a tree-sitter mode, as
    /// lisp.el finds it: from the comments above it to its end. The one
    /// around `pos` or after it; with `back`, for an argument that
    /// isn't positive, the one before `pos` when `pos` is after its end.
    pub(super) fn ts_defun_to_mark(&self, pos: usize, back: bool) -> Range<usize> {
        let mut beg = self.bod_comments(pos);
        let mut end = self.lisp_end_of_defun(beg);
        if (end <= pos && !back) || beg == 0 {
            end = self.lisp_end_of_defun(pos);
            beg = self.bod_comments(end);
        }
        beg..end
    }

    /// Lisp's `end-of-defun` with no argument, over the tree-sitter
    /// motions: the end of the defun that the line's end is in, or else
    /// of the next one. With no next one to start from it stays at
    /// `pos`, but for the blanks after it, which it skips all the same.
    pub(super) fn lisp_end_of_defun(&self, pos: usize) -> usize {
        let eol = self.text.eol(pos);
        let beg = self.ts_defun_raw(eol, 1, false).unwrap_or(eol);
        let end = self.ts_defun_raw(beg, 1, true).unwrap_or(beg);
        let p = self.skip_after(end);
        if p > pos {
            return p;
        }
        let Some(next) = self.ts_defun_raw(pos, -1, false) else {
            return self.skip_after(pos);
        };
        let end = self.ts_defun_raw(next, 1, true).unwrap_or(next);
        self.skip_after(end)
    }

    /// `mark-defun` in a tree-sitter mode: lisp.el's, from the comments
    /// above the defun to after its end, and the blank lines before.
    pub(super) fn ts_mark_defun(&self, pos: usize) -> Range<usize> {
        let beg = self.ts_defun_to_mark(pos, false).start;
        let mark = self.lisp_end_of_defun(beg);
        let start = match self
            .text
            .chars_before(beg)
            .find(|&(_, c)| !c.is_whitespace())
        {
            Some((q, _)) => self.text.next_char_pos(self.text.eol(q)).min(beg),
            None => 0,
        };
        start.min(mark)..start.max(mark)
    }

    /// `treesit-beginning-of-defun` (negative `n`) or
    /// `treesit-end-of-defun`: where it leaves point; `pos` itself when it
    /// fails, as it then doesn't move.
    pub(super) fn ts_defun_motion(&self, pos: usize, n: i64, end: bool) -> Option<usize> {
        self.things()?;
        Some(self.ts_defun_raw(pos, n, end).unwrap_or(pos))
    }
}
