//! The language table (design §15.1) and language detection.

use std::path::Path;

/// A language with a grammar. Text mode has none.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Lang {
    Go,
    TypeScript,
    Tsx,
    Rust,
    Yaml,
    Json,
    Sql,
    Proto,
    Terraform,
    Hcl,
    Starlark,
    Bash,
    Make,
    Python,
    Markdown,
    Toml,
    C,
    Cpp,
    Java,
    JavaScript,
    Diff,
    Dockerfile,
    GoMod,
    GoWork,
    Just,
    TextProto,
    Query,
    Zig,
    Cmake,
    Lua,
    CSharp,
    Css,
    Html,
    Mhtml,
    Kotlin,
    Swift,
    Ruby,
    Php,
    Elixir,
    Erb,
    Vue,
    Svelte,
    Heex,
    Nix,
    Dart,
    Scala,
    Xml,
    Graphql,
    Scss,
    Astro,
    Prisma,
    Latex,
    Typst,
    Haskell,
    Ocaml,
    OcamlInterface,
    Clojure,
    Erlang,
    Gleam,
    Fish,
    Nu,
    Odin,
    Glsl,
    Wgsl,
    Cue,
    Rego,
}

/// How lines are indented (design §15.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndentStrategy {
    /// A rule table for the language.
    Rules,
    /// The innermost enclosing bracket's line, plus the offset.
    Generic,
    /// A list of plausible columns that repeated `TAB` cycles through
    /// (Python, Starlark).
    Cycling,
    /// `TAB` in a recipe inserts a tab; elsewhere, generic.
    Makefile,
    /// Justfiles: a recipe's lines keep their indentation; a new one
    /// lines up with the line before it in the recipe, or goes one level
    /// in after the recipe's header.
    Justfile,
    /// No indentation engine: `indent-relative`, as in text mode.
    None,
}

pub struct Language {
    pub lang: Lang,
    /// The name used for the query directory and `[language.NAME]` in the
    /// config: `go`.
    pub name: &'static str,
    /// The mode name shown in the mode line, as the author's Emacs mode
    /// shows it: `Go`, `Shell-script[bash]`.
    pub mode_name: &'static str,
    /// File-name patterns: an exact name (`BUILD`), `*` and a suffix
    /// (`*.go`) or a prefix and `*` (`Dockerfile.*`). After a directory's
    /// name and `/`, the pattern is for files anywhere under a directory
    /// of that name (`queries/*.scm`).
    pub files: &'static [&'static str],
    /// Interpreters named on a `#!` line.
    pub interpreters: &'static [&'static str],
    /// Names accepted in a `-*- mode: NAME -*-` cookie, without `-mode`.
    pub cookies: &'static [&'static str],
    pub grammar: fn() -> tree_sitter::Language,
    /// `comment-start` and `comment-end`, as the Emacs mode sets them.
    /// `comment-padding` (one space) goes after a start that doesn't end
    /// in a space.
    pub comment_start: Option<&'static str>,
    pub comment_end: &'static str,
    pub indent: IndentStrategy,
    /// `indent-offset`: columns per level.
    pub indent_offset: usize,
    /// `indent-tabs-mode`, where the Emacs mode sets it; `None` leaves the
    /// global setting.
    pub tabs: Option<bool>,
    /// Typing one of these reindents the line (`electric-indent-chars`,
    /// as the Emacs mode has them, or the keys CC Mode's electric commands
    /// are on). With `\n`, `RET` also reindents the line it ends, which
    /// Emacs skips in modes whose `indent-line-function` can't reindent
    /// or that set `electric-indent-inhibit`.
    pub electric: &'static str,
    /// The ASCII characters besides letters and digits that are part of a
    /// symbol, as the Emacs mode's syntax table has them (rust-mode's has
    /// `=`, sh-mode's `-` and `.`). `C-M-f` moves over a symbol. A mode's
    /// punctuation that is part of words is `Mode::word_punct` in
    /// noel-core.
    pub symbol_chars: &'static str,
    /// Node kinds that `C-M-a`, `C-M-e` and `C-M-h` treat as defuns.
    pub defuns: &'static [&'static str],
}

fn typescript() -> tree_sitter::Language {
    tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()
}

fn tsx() -> tree_sitter::Language {
    tree_sitter_typescript::LANGUAGE_TSX.into()
}

fn xml() -> tree_sitter::Language {
    tree_sitter_xml::LANGUAGE_XML.into()
}

fn ocaml() -> tree_sitter::Language {
    tree_sitter_ocaml::LANGUAGE_OCAML.into()
}

fn ocaml_interface() -> tree_sitter::Language {
    tree_sitter_ocaml::LANGUAGE_OCAML_INTERFACE.into()
}

fn glsl() -> tree_sitter::Language {
    tree_sitter_glsl::LANGUAGE_GLSL.into()
}

const OCAML_DEFUNS: &[&str] = &[
    "value_definition",
    "value_specification",
    "type_definition",
    "module_definition",
    "module_type_definition",
    "exception_definition",
    "external",
    "class_definition",
    "class_type_definition",
    "method_definition",
    "method_specification",
];

macro_rules! grammar {
    ($krate:ident) => {{
        fn f() -> tree_sitter::Language {
            $krate::LANGUAGE.into()
        }
        f
    }};
}

// As the oracle Emacs's js-ts-mode and typescript-ts-mode have them: js-mode
// and typescript-mode only know `function`. A `lexical_declaration`
// (`const f = () => {}`) counts at top level only (structure/defun.rs).
const JS_DEFUNS: &[&str] = &[
    "function_declaration",
    "generator_function_declaration",
    "class_declaration",
    "method_definition",
    "lexical_declaration",
];

const TS_DEFUNS: &[&str] = &[
    "function_declaration",
    "generator_function_declaration",
    "class_declaration",
    "abstract_class_declaration",
    "method_definition",
    "lexical_declaration",
];

pub(crate) const PHP_DEFUNS: &[&str] = &[
    "class_declaration",
    "interface_declaration",
    "trait_declaration",
    "enum_declaration",
    "function_definition",
    "method_declaration",
    "namespace_definition",
];

pub(crate) const HEEX_DEFUNS: &[&str] = &["tag", "component", "slot"];

/// java-ts-mode's defuns: the kinds its `treesit-defun-type-regexp`,
/// which isn't anchored, matches.
pub(crate) const JAVA_DEFUNS: &[&str] = &[
    "method_declaration",
    "class_declaration",
    "record_declaration",
    "interface_declaration",
    "enum_declaration",
    "import_declaration",
    "package_declaration",
    "module_declaration",
    "constructor_declaration",
    "compact_constructor_declaration",
];

/// Every language, in the order their file patterns are checked: later
/// entries win, as later `auto-mode-alist` entries do in the author's
/// `init.el`.
pub static LANGUAGES: &[Language] = &[
    Language {
        lang: Lang::Bash,
        name: "bash",
        mode_name: "Bash",
        files: &[
            "*.sh",
            "*.bash",
            ".bashrc",
            ".bash_profile",
            ".profile",
            ".zshrc",
        ],
        interpreters: &["bash", "sh", "dash", "ksh", "zsh"],
        cookies: &["sh", "shell-script", "bash"],
        grammar: grammar!(tree_sitter_bash),
        comment_start: Some("# "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 4,
        tabs: None,
        electric: "\n",
        symbol_chars: "*+-_",
        defuns: &["function_definition"],
    },
    Language {
        lang: Lang::C,
        name: "c",
        mode_name: "C/*",
        files: &["*.c", "*.h"],
        interpreters: &[],
        cookies: &["c"],
        grammar: grammar!(tree_sitter_c),
        comment_start: Some("/* "),
        comment_end: " */",
        indent: IndentStrategy::Rules,
        indent_offset: 2,
        tabs: None,
        electric: "\n{}():;,#",
        symbol_chars: "_",
        // Top-level declarations with braces, as in CC Mode; the specifiers
        // only with a body and at top level (structure/defun.rs).
        defuns: &[
            "function_definition",
            "type_definition",
            "struct_specifier",
            "union_specifier",
            "enum_specifier",
        ],
    },
    Language {
        lang: Lang::Cpp,
        name: "cpp",
        // c-ts-mode-set-modeline's: the mode's name and its comment
        // style.
        mode_name: "C++//",
        // The oracle Emacs's `auto-mode-alist` entries for c++-mode. A
        // `*.h` file is C++ when it reads as C++ (`cpp_header`).
        files: &[
            "*.cc", "*.hh", "*.cpp", "*.hpp", "*.cxx", "*.hxx", "*.c++", "*.h++", "*.C", "*.CC",
            "*.H", "*.HH", "*.ii",
        ],
        interpreters: &[],
        cookies: &["c++", "c++-ts"],
        grammar: grammar!(tree_sitter_cpp),
        comment_start: Some("// "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        // c-ts-indent-offset.
        indent_offset: 2,
        tabs: None,
        electric: "\n{}():;,#",
        symbol_chars: "_",
        // What c-ts-base-mode's treesit-defun-type-regexp matches, less
        // the preprocessor's definitions.
        defuns: &[
            "function_definition",
            "type_definition",
            "struct_specifier",
            "union_specifier",
            "enum_specifier",
            "class_specifier",
            "namespace_definition",
        ],
    },
    Language {
        lang: Lang::CSharp,
        name: "csharp",
        mode_name: "C#",
        files: &["*.cs"],
        interpreters: &[],
        cookies: &["csharp", "csharp-ts"],
        grammar: grammar!(tree_sitter_c_sharp),
        comment_start: Some("// "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        // csharp-ts-indent-offset.
        indent_offset: 4,
        tabs: None,
        electric: "\n{}():;,",
        // CC Mode's syntax table, with `@` for a verbatim name, and `$`,
        // a word's character there, which starts an interpolated string.
        symbol_chars: "_@$",
        // What csharp-ts-mode's treesit-defun-type-regexp, `declaration`,
        // matches among the kinds that hold code of their own.
        defuns: &[
            "class_declaration",
            "struct_declaration",
            "interface_declaration",
            "record_declaration",
            "enum_declaration",
            "namespace_declaration",
            "method_declaration",
            "constructor_declaration",
            "destructor_declaration",
            "operator_declaration",
            "conversion_operator_declaration",
            "property_declaration",
            "indexer_declaration",
            "event_declaration",
            "delegate_declaration",
        ],
    },
    Language {
        lang: Lang::Cmake,
        name: "cmake",
        mode_name: "CMake",
        files: &["CMakeLists.txt", "*.cmake"],
        interpreters: &[],
        cookies: &["cmake", "cmake-ts"],
        grammar: grammar!(tree_sitter_cmake),
        comment_start: Some("# "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        // cmake-ts-indent-offset.
        indent_offset: 2,
        tabs: None,
        electric: "\n",
        symbol_chars: "&*+-/<=>_|",
        // cmake-ts-mode's treesit-defun-type-regexp.
        defuns: &["function_def", "macro_def"],
    },
    Language {
        lang: Lang::Css,
        name: "css",
        mode_name: "CSS",
        files: &["*.css"],
        interpreters: &[],
        cookies: &["css", "css-ts"],
        grammar: grammar!(tree_sitter_css),
        comment_start: Some("/*"),
        comment_end: "*/",
        indent: IndentStrategy::Rules,
        // css-indent-offset.
        indent_offset: 4,
        tabs: None,
        electric: "\n};",
        symbol_chars: "#-.@_|",
        // css--treesit-defun-type-regexp.
        defuns: &["rule_set", "keyframe_block"],
    },
    Language {
        lang: Lang::Html,
        name: "html",
        mode_name: "HTML",
        // Emacs's html-ts-mode registers no auto-mode-alist entries,
        // leaving HTML files to mhtml-ts-mode.
        files: &[],
        interpreters: &[],
        cookies: &["html", "html-ts"],
        grammar: grammar!(tree_sitter_html),
        comment_start: Some("<!-- "),
        comment_end: " -->",
        indent: IndentStrategy::Rules,
        // html-ts-indent-offset.
        indent_offset: 2,
        tabs: None,
        electric: "\n",
        symbol_chars: "&*+-./:=_|",
        defuns: &["element", "script_element", "style_element"],
    },
    Language {
        lang: Lang::Mhtml,
        name: "mhtml",
        mode_name: "HTML+",
        files: &["*.html", "*.htm", "*.shtml", "*.shtm", "*.xhtml", "*.xhtm"],
        interpreters: &[],
        cookies: &["mhtml", "mhtml-ts"],
        grammar: grammar!(tree_sitter_html),
        comment_start: Some("<!-- "),
        comment_end: " -->",
        indent: IndentStrategy::Rules,
        // html-ts-indent-offset.
        indent_offset: 2,
        tabs: None,
        electric: "\n",
        symbol_chars: "&*+-./:=_|",
        defuns: &["element", "script_element", "style_element"],
    },
    Language {
        lang: Lang::Diff,
        name: "diff",
        mode_name: "Diff",
        files: &["*.diff", "*.patch"],
        interpreters: &[],
        cookies: &["diff"],
        grammar: grammar!(tree_sitter_diff),
        comment_start: None,
        comment_end: "",
        indent: IndentStrategy::None,
        indent_offset: 0,
        tabs: None,
        electric: "",
        symbol_chars: "&*+-/<=>_|",
        defuns: &[],
    },
    Language {
        lang: Lang::Java,
        name: "java",
        mode_name: "Java",
        files: &["*.java"],
        interpreters: &[],
        cookies: &["java", "java-ts"],
        grammar: grammar!(tree_sitter_java),
        comment_start: Some("// "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 4,
        tabs: None,
        electric: "\n{}():;,",
        symbol_chars: "_",
        // What java-ts-mode's treesit-defun-type-regexp matches.
        defuns: JAVA_DEFUNS,
    },
    Language {
        lang: Lang::JavaScript,
        name: "javascript",
        mode_name: "JavaScript",
        files: &["*.js", "*.mjs", "*.cjs", "*.jsx"],
        interpreters: &["node", "nodejs"],
        cookies: &["js", "javascript"],
        grammar: grammar!(tree_sitter_javascript),
        comment_start: Some("// "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 4,
        tabs: None,
        electric: "\n{}():;,<>/",
        symbol_chars: "_$",
        defuns: JS_DEFUNS,
    },
    Language {
        lang: Lang::Lua,
        name: "lua",
        mode_name: "Lua",
        files: &["*.lua"],
        interpreters: &["lua"],
        cookies: &["lua", "lua-ts"],
        grammar: grammar!(tree_sitter_lua),
        // lua-ts-mode's, which `comment-padding` follows.
        comment_start: Some("--"),
        comment_end: "",
        indent: IndentStrategy::Rules,
        // lua-ts-indent-offset.
        indent_offset: 4,
        tabs: None,
        electric: "\n",
        // The standard syntax table's, less what lua-ts-mode's makes
        // punctuation: `+-*/%^~<>=`.
        symbol_chars: "&_|",
        // lua-ts-mode's treesit-defun-type-regexp.
        defuns: &["function_declaration", "function_definition"],
    },
    Language {
        lang: Lang::Make,
        name: "make",
        mode_name: "GNUmakefile",
        files: &["Makefile", "makefile", "GNUmakefile", "*.mk", "*.make"],
        interpreters: &["make"],
        cookies: &["makefile", "makefile-gmake"],
        grammar: grammar!(tree_sitter_make),
        comment_start: Some("#"),
        comment_end: "",
        indent: IndentStrategy::Makefile,
        indent_offset: 8,
        tabs: Some(true),
        electric: "",
        symbol_chars: "%&*+-/<>_|",
        defuns: &["rule"],
    },
    Language {
        lang: Lang::Markdown,
        name: "markdown",
        mode_name: "Markdown",
        files: &["*.md", "*.markdown", "*.mdx"],
        interpreters: &[],
        cookies: &["markdown"],
        grammar: grammar!(tree_sitter_md),
        // markdown-ts-mode's HTML comments.
        comment_start: Some("<!-- "),
        comment_end: " -->",
        indent: IndentStrategy::None,
        indent_offset: 0,
        tabs: None,
        electric: "",
        symbol_chars: "&*+-/<=>_|",
        defuns: &[],
    },
    Language {
        lang: Lang::Python,
        name: "python",
        mode_name: "Python",
        files: &["*.py", "*.pyi", "*.pyw"],
        interpreters: &["python", "python2", "python3"],
        cookies: &["python"],
        grammar: grammar!(tree_sitter_python),
        comment_start: Some("# "),
        comment_end: "",
        indent: IndentStrategy::Cycling,
        indent_offset: 4,
        tabs: Some(false),
        electric: ":",
        symbol_chars: "_",
        defuns: &["function_definition", "class_definition"],
    },
    Language {
        lang: Lang::Sql,
        name: "sql",
        mode_name: "SQL[ANSI]",
        files: &["*.sql"],
        interpreters: &[],
        cookies: &["sql"],
        grammar: grammar!(tree_sitter_sql),
        comment_start: Some("--"),
        comment_end: "",
        // sql-mode has no indentation engine.
        indent: IndentStrategy::None,
        indent_offset: 0,
        tabs: None,
        electric: "",
        symbol_chars: "_",
        defuns: &[],
    },
    Language {
        lang: Lang::Toml,
        name: "toml",
        mode_name: "TOML",
        files: &["*.toml", "Cargo.lock"],
        interpreters: &[],
        cookies: &["conf-toml", "toml"],
        grammar: grammar!(tree_sitter_toml_ng),
        comment_start: Some("# "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 2,
        tabs: None,
        electric: "\n",
        symbol_chars: "$%&*+-/<>_|",
        defuns: &["table", "table_array_element"],
    },
    // The rest come from the author's `init.el`, which adds them after
    // Emacs's own entries.
    Language {
        lang: Lang::Starlark,
        name: "starlark",
        mode_name: "Bazel",
        // `*.star` is noel's: Starlark's own extension, outside Bazel,
        // which neither Emacs nor the author's bazel-mode opens. So is
        // `BUCK`, Buck's build file, which is Starlark too.
        files: &[
            "BUILD",
            "BUILD.bazel",
            "WORKSPACE",
            "WORKSPACE.bazel",
            "MODULE.bazel",
            "*.bzl",
            "*.bazel",
            "*.BUILD",
            "*.star",
            "BUCK",
        ],
        interpreters: &[],
        cookies: &["bazel", "starlark"],
        grammar: grammar!(tree_sitter_starlark),
        comment_start: Some("# "),
        comment_end: "",
        indent: IndentStrategy::Cycling,
        indent_offset: 4,
        tabs: None,
        electric: "",
        symbol_chars: "&*+-/<=>_|",
        defuns: &["function_definition"],
    },
    Language {
        lang: Lang::Go,
        name: "go",
        mode_name: "Go",
        files: &["*.go"],
        interpreters: &[],
        cookies: &["go"],
        grammar: grammar!(tree_sitter_go),
        comment_start: Some("// "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        // go-ts-mode-indent-offset, as the author's go-ts-mode-hook sets it.
        indent_offset: 8,
        tabs: Some(true),
        electric: "\n{}()",
        symbol_chars: "_",
        // go-mode's defuns are `func`s only.
        defuns: &["function_declaration", "method_declaration"],
    },
    Language {
        lang: Lang::TypeScript,
        name: "typescript",
        mode_name: "TypeScript",
        files: &["*.ts", "*.mts", "*.cts"],
        interpreters: &["deno", "ts-node"],
        cookies: &["typescript"],
        grammar: typescript,
        comment_start: Some("// "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 2,
        tabs: None,
        electric: "\n{}():;,<>/",
        symbol_chars: "_$",
        defuns: TS_DEFUNS,
    },
    Language {
        lang: Lang::Tsx,
        name: "tsx",
        mode_name: "TypeScript[TSX]",
        files: &["*.tsx"],
        interpreters: &[],
        cookies: &["tsx"],
        grammar: tsx,
        comment_start: Some("// "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 2,
        tabs: None,
        electric: "\n{}():;,<>/",
        symbol_chars: "_$",
        defuns: TS_DEFUNS,
    },
    Language {
        lang: Lang::Yaml,
        name: "yaml",
        mode_name: "YAML",
        files: &["*.yml", "*.yaml"],
        interpreters: &[],
        cookies: &["yaml"],
        grammar: grammar!(tree_sitter_yaml),
        comment_start: Some("# "),
        comment_end: "",
        // yaml-ts-mode indents as `indent-relative` does.
        indent: IndentStrategy::None,
        indent_offset: 2,
        tabs: Some(false),
        // No reindenting after RET, as `indent-relative` has it.
        electric: "",
        symbol_chars: "$%+-/<=>_|",
        defuns: &[],
    },
    Language {
        lang: Lang::Proto,
        name: "proto",
        mode_name: "Protocol-Buffers",
        files: &["*.proto"],
        interpreters: &[],
        cookies: &["protobuf"],
        grammar: grammar!(tree_sitter_proto),
        comment_start: Some("// "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 2,
        tabs: None,
        electric: "\n",
        symbol_chars: "&*+-/<=>_|",
        defuns: &["message", "enum", "service", "rpc"],
    },
    Language {
        lang: Lang::Hcl,
        name: "hcl",
        mode_name: "HCL",
        // Nomad's job files are HCL, and the author's hcl-mode opens
        // them.
        files: &["*.hcl", "*.nomad"],
        interpreters: &[],
        cookies: &["hcl"],
        grammar: grammar!(tree_sitter_hcl),
        comment_start: Some("#"),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 2,
        tabs: None,
        electric: "\n{}[]",
        symbol_chars: "$%&+-<>_|",
        defuns: &["block"],
    },
    Language {
        lang: Lang::Terraform,
        name: "terraform",
        mode_name: "Terraform",
        files: &["*.tf", "*.tfvars"],
        interpreters: &[],
        cookies: &["terraform"],
        grammar: grammar!(tree_sitter_hcl),
        comment_start: Some("#"),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 2,
        tabs: None,
        electric: "\n{}[]",
        symbol_chars: "$%&+-<>_|",
        defuns: &["block"],
    },
    Language {
        lang: Lang::Json,
        name: "json",
        mode_name: "JSON",
        files: &["*.json", "*.jsonc", "*.jsonl", "*.ndjson"],
        interpreters: &[],
        cookies: &["json", "js-json", "jsonc"],
        grammar: grammar!(tree_sitter_json),
        comment_start: Some("// "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 2,
        tabs: None,
        electric: "\n{}():;,",
        symbol_chars: "_",
        defuns: &[],
    },
    Language {
        lang: Lang::Rust,
        name: "rust",
        mode_name: "Rust",
        files: &["*.rs"],
        interpreters: &[],
        cookies: &["rust"],
        grammar: grammar!(tree_sitter_rust),
        comment_start: Some("// "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 4,
        tabs: Some(false),
        electric: "\n{}():;,#",
        symbol_chars: "_",
        defuns: &[
            // rust-ts-mode's, as structure/treesit.rs has them.
            "function_item",
            "struct_item",
            "enum_item",
            "impl_item",
        ],
    },
    // Vendored grammars (`third_party/grammars/`). The author's Emacs has
    // a mode only for go.mod: go-mode's go-dot-mod-mode.
    Language {
        lang: Lang::Dockerfile,
        name: "dockerfile",
        mode_name: "Dockerfile",
        files: &[
            "Dockerfile",
            "Dockerfile.*",
            "*.dockerfile",
            "*.Dockerfile",
            "Containerfile",
            "Containerfile.*",
        ],
        interpreters: &[],
        cookies: &["dockerfile", "dockerfile-ts"],
        grammar: grammar!(tree_sitter_dockerfile),
        comment_start: Some("# "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 4,
        tabs: None,
        electric: "\n",
        symbol_chars: "$%&*+-/<=>_|",
        defuns: &[],
    },
    Language {
        lang: Lang::GoMod,
        name: "gomod",
        mode_name: "Go Mod",
        files: &["go.mod"],
        interpreters: &[],
        cookies: &["go-mod-ts", "go-dot-mod"],
        grammar: grammar!(tree_sitter_gomod),
        comment_start: Some("// "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 8,
        tabs: Some(true),
        // go-mod-ts-mode-indent-offset, and its treesit indentation
        // reindents the line RET ends.
        electric: "\n",
        symbol_chars: "&*+-<=>_|",
        defuns: &[],
    },
    Language {
        lang: Lang::GoWork,
        name: "gowork",
        mode_name: "Go Work",
        files: &["go.work"],
        interpreters: &[],
        cookies: &["go-work-ts", "go-work", "go-dot-work"],
        grammar: grammar!(tree_sitter_gowork),
        comment_start: Some("// "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 8,
        tabs: Some(true),
        // go-ts-indent-offset, and its treesit indentation reindents the
        // line RET ends.
        electric: "\n",
        // go-work-ts-mode inherits prog-mode's syntax table, where `/`
        // stays a symbol constituent (unlike go-mod-ts-mode).
        symbol_chars: "&*+-/<=>_|",
        defuns: &[],
    },
    Language {
        lang: Lang::Just,
        name: "just",
        mode_name: "Just",
        files: &["justfile", "Justfile", ".justfile", "*.just"],
        interpreters: &["just"],
        cookies: &["just"],
        grammar: grammar!(tree_sitter_just),
        comment_start: Some("#"),
        comment_end: "",
        indent: IndentStrategy::Justfile,
        indent_offset: 4,
        tabs: None,
        electric: "",
        symbol_chars: "&*+-/<=>_|",
        defuns: &["recipe"],
    },
    // Protocol Buffers' text format. No Emacs mode the author has edits
    // it: the mode is noel's own, set up as protobuf-ts-mode is, but
    // with spaces, as txtpbfmt indents.
    Language {
        lang: Lang::TextProto,
        name: "textproto",
        mode_name: "Text-Proto",
        files: &["*.textproto", "*.txtpb", "*.textpb", "*.pbtxt"],
        interpreters: &[],
        cookies: &["textproto", "prototext"],
        grammar: grammar!(tree_sitter_textproto),
        comment_start: Some("# "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 2,
        tabs: Some(false),
        electric: "\n",
        symbol_chars: "&*+-/<=>_|",
        defuns: &[],
    },
    // Tree-sitter's queries, noel's own among them (`runtime/queries`).
    // Emacs opens a `*.scm` file as Scheme, which the ones under a
    // `queries` directory aren't: the mode is noel's own, and indents
    // them as noel's queries are written.
    Language {
        lang: Lang::Query,
        name: "query",
        mode_name: "TS-Query",
        files: &["queries/*.scm"],
        interpreters: &[],
        cookies: &["ts-query", "tree-sitter-query"],
        grammar: grammar!(tree_sitter_tsquery),
        comment_start: Some(";; "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 2,
        tabs: Some(false),
        electric: "\n",
        // A capture, a predicate and a field's name are each a symbol:
        // `@string.escape`, `#any-of?`, `key:`.
        symbol_chars: "!#-./:?@_",
        defuns: &[],
    },
    // Zig. Emacs has no mode for it, and the author's has no package:
    // the mode is noel's own, set up as rust-ts-mode is, and indents as
    // `zig fmt` does. A `*.zon` file is a Zig value.
    Language {
        lang: Lang::Zig,
        name: "zig",
        mode_name: "Zig",
        files: &["*.zig", "*.zon"],
        interpreters: &[],
        cookies: &["zig", "zig-ts"],
        grammar: grammar!(tree_sitter_zig),
        comment_start: Some("// "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 4,
        tabs: Some(false),
        electric: "\n{}();,",
        // A builtin's `@` is part of its name: `@import`.
        symbol_chars: "@_",
        defuns: &["function_declaration", "test_declaration"],
    },
    // Kotlin. Emacs has no built-in mode for it: the mode is noel's own,
    // named `kotlin-ts-mode` as eglot's table has it, and indents by the
    // official Kotlin coding conventions (4 spaces).
    Language {
        lang: Lang::Kotlin,
        name: "kotlin",
        mode_name: "Kotlin",
        files: &["*.kt", "*.kts"],
        interpreters: &["kotlin", "kscript"],
        cookies: &["kotlin", "kotlin-ts"],
        grammar: grammar!(tree_sitter_kotlin),
        comment_start: Some("// "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 4,
        tabs: Some(false),
        electric: "\n{}()[]:;,",
        symbol_chars: "_",
        defuns: &[
            "function_declaration",
            "class_declaration",
            "object_declaration",
            "companion_object",
            "secondary_constructor",
            "anonymous_initializer",
            "type_alias",
        ],
    },
    // Swift. Emacs has no mode for it, so the mode is noel's own,
    // with 4-space indentation (Xcode / Swift.org style).
    Language {
        lang: Lang::Swift,
        name: "swift",
        mode_name: "Swift",
        files: &["*.swift", "*.swiftinterface"],
        interpreters: &["swift"],
        cookies: &["swift", "swift-ts"],
        grammar: grammar!(tree_sitter_swift),
        comment_start: Some("// "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 4,
        tabs: Some(false),
        electric: "\n{}():;,#",
        // Attributes (`@MainActor`), directives/macros (`#Preview`, `#if`),
        // shorthand closure args & projected values (`$0`, `$state`), and `_`.
        symbol_chars: "@#$_",
        defuns: &[
            "function_declaration",
            "protocol_function_declaration",
            "init_declaration",
            "deinit_declaration",
            "subscript_declaration",
            "class_declaration",
            "protocol_declaration",
            "macro_declaration",
        ],
    },
    Language {
        lang: Lang::Ruby,
        name: "ruby",
        mode_name: "Ruby",
        files: &[
            "*.rb",
            "*.rbw",
            "*.ru",
            "*.rake",
            "*.thor",
            "*.axlsx",
            "*.jbuilder",
            "*.rabl",
            "*.gemspec",
            "*.podspec",
            "Gemfile",
            "Rakefile",
            "Capfile",
            "Thorfile",
            "Puppetfile",
            "Berksfile",
            "Brewfile",
            "Fastfile",
            "Vagrantfile",
            "Guardfile",
            "Podfile",
        ],
        interpreters: &["ruby", "jruby", "rbx"],
        cookies: &["ruby", "ruby-ts"],
        grammar: grammar!(tree_sitter_ruby),
        comment_start: Some("# "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 2,
        tabs: Some(false),
        electric: "\n",
        symbol_chars: "_",
        defuns: &[
            "method",
            "singleton_method",
            "class",
            "module",
            "singleton_class",
        ],
    },
    Language {
        lang: Lang::Php,
        name: "php",
        mode_name: "PHP",
        files: &[
            "*.php",
            "*.phps",
            "*.php3",
            "*.php4",
            "*.php5",
            "*.phtml",
            "*.inc",
            "*.stub",
            ".php_cs",
            ".php_cs.dist",
        ],
        interpreters: &["php"],
        cookies: &["php", "php-ts", "phps"],
        grammar: || tree_sitter_php::LANGUAGE_PHP.into(),
        comment_start: Some("// "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 4,
        tabs: None,
        electric: "\n{}():;,",
        symbol_chars: "$_",
        defuns: PHP_DEFUNS,
    },
    Language {
        lang: Lang::Elixir,
        name: "elixir",
        mode_name: "Elixir",
        files: &["*.ex", "*.exs", "*.elixir", "mix.lock"],
        interpreters: &["elixir"],
        cookies: &["elixir", "elixir-ts"],
        grammar: grammar!(tree_sitter_elixir),
        comment_start: Some("# "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 2,
        tabs: None,
        electric: "\n",
        symbol_chars: "!$%&=?_~",
        defuns: &["call"],
    },
    Language {
        lang: Lang::Erb,
        name: "erb",
        mode_name: "ERB",
        files: &["*.erb"],
        interpreters: &[],
        cookies: &["erb", "erb-ts"],
        grammar: grammar!(tree_sitter_embedded_template),
        comment_start: Some("<!-- "),
        comment_end: " -->",
        indent: IndentStrategy::Rules,
        indent_offset: 2,
        tabs: None,
        electric: "\n",
        symbol_chars: "$%&*+-./:=_|",
        defuns: &["directive", "output_directive"],
    },
    Language {
        lang: Lang::Vue,
        name: "vue",
        mode_name: "Vue",
        files: &["*.vue"],
        interpreters: &[],
        cookies: &["vue", "vue-ts"],
        grammar: grammar!(tree_sitter_vue_next),
        comment_start: Some("<!-- "),
        comment_end: " -->",
        indent: IndentStrategy::Rules,
        indent_offset: 2,
        tabs: None,
        electric: "\n",
        symbol_chars: "$%&*+-./:=_|",
        defuns: &[
            "element",
            "template_element",
            "script_element",
            "style_element",
        ],
    },
    Language {
        lang: Lang::Svelte,
        name: "svelte",
        mode_name: "Svelte",
        files: &["*.svelte"],
        interpreters: &[],
        cookies: &["svelte", "svelte-ts"],
        grammar: grammar!(tree_sitter_svelte_ng),
        comment_start: Some("<!-- "),
        comment_end: " -->",
        indent: IndentStrategy::Rules,
        indent_offset: 2,
        tabs: None,
        electric: "\n",
        symbol_chars: "$%&*+-./:=_|",
        defuns: &[
            "element",
            "template_element",
            "script_element",
            "style_element",
        ],
    },
    Language {
        lang: Lang::Heex,
        name: "heex",
        mode_name: "HEEx",
        files: &["*.heex", "*.eex", "*.leex"],
        interpreters: &[],
        cookies: &["heex", "heex-ts"],
        grammar: grammar!(tree_sitter_heex),
        comment_start: Some("<!-- "),
        comment_end: " -->",
        indent: IndentStrategy::Rules,
        indent_offset: 2,
        tabs: None,
        electric: "\n",
        symbol_chars: "$%&*+-./:=_|",
        defuns: HEEX_DEFUNS,
    },
    Language {
        lang: Lang::Nix,
        name: "nix",
        mode_name: "Nix",
        files: &["*.nix"],
        interpreters: &[],
        cookies: &["nix", "nix-ts"],
        grammar: grammar!(tree_sitter_nix),
        comment_start: Some("# "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 2,
        tabs: Some(false),
        electric: "\n}])",
        symbol_chars: "_'-",
        defuns: &["binding"],
    },
    Language {
        lang: Lang::Dart,
        name: "dart",
        mode_name: "Dart",
        files: &["*.dart"],
        interpreters: &["dart"],
        cookies: &["dart", "dart-ts"],
        grammar: grammar!(tree_sitter_dart),
        comment_start: Some("// "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 2,
        tabs: Some(false),
        electric: "\n}])",
        symbol_chars: "_$",
        defuns: &[
            "class_declaration",
            "enum_declaration",
            "mixin_declaration",
            "extension_declaration",
            "extension_type_declaration",
            "function_declaration",
            "method_declaration",
            "getter_declaration",
            "setter_declaration",
            "type_alias",
        ],
    },
    Language {
        lang: Lang::Scala,
        name: "scala",
        mode_name: "Scala",
        files: &["*.scala", "*.sc", "*.sbt"],
        interpreters: &["scala", "scala-cli", "amm"],
        cookies: &["scala", "scala-ts"],
        grammar: grammar!(tree_sitter_scala),
        comment_start: Some("// "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 2,
        tabs: Some(false),
        electric: "\n}])",
        symbol_chars: "_$",
        defuns: &[
            "object_definition",
            "class_definition",
            "trait_definition",
            "enum_definition",
            "function_definition",
            "function_declaration",
            "type_definition",
            "given_definition",
            "extension_definition",
        ],
    },
    Language {
        lang: Lang::Xml,
        name: "xml",
        mode_name: "XML",
        files: &[
            "*.xml",
            "*.svg",
            "*.xsl",
            "*.xslt",
            "*.xsd",
            "*.plist",
            "*.csproj",
            "*.fsproj",
            "*.vbproj",
            "*.props",
            "*.targets",
            "*.dbk",
            "*.docbook",
            "*.slnx",
            "*.rss",
            "*.atom",
            "*.wsdl",
            "*.rng",
            "*.xaml",
            "*.pom",
        ],
        interpreters: &[],
        cookies: &["xml", "nxml", "xml-ts"],
        grammar: xml,
        comment_start: Some("<!-- "),
        comment_end: " -->",
        indent: IndentStrategy::Rules,
        indent_offset: 2,
        tabs: None,
        electric: "\n>",
        symbol_chars: "&*+-./:=_|",
        defuns: &["element"],
    },
    Language {
        lang: Lang::Graphql,
        name: "graphql",
        mode_name: "GraphQL",
        files: &["*.graphql", "*.gql", "*.graphqls"],
        interpreters: &[],
        cookies: &["graphql", "graphql-ts"],
        grammar: grammar!(tree_sitter_graphql),
        comment_start: Some("# "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 2,
        tabs: Some(false),
        electric: "\n}])",
        symbol_chars: "_@$",
        defuns: &[
            "operation_definition",
            "fragment_definition",
            "object_type_definition",
            "interface_type_definition",
            "union_type_definition",
            "enum_type_definition",
            "input_object_type_definition",
            "scalar_type_definition",
            "directive_definition",
            "schema_definition",
            "object_type_extension",
            "interface_type_extension",
            "union_type_extension",
            "enum_type_extension",
            "input_object_type_extension",
            "scalar_type_extension",
            "schema_extension",
        ],
    },
    Language {
        lang: Lang::Scss,
        name: "scss",
        mode_name: "SCSS",
        files: &["*.scss"],
        interpreters: &[],
        cookies: &["scss", "scss-ts"],
        grammar: grammar!(tree_sitter_scss_modern),
        comment_start: Some("// "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 2,
        tabs: Some(false),
        electric: "\n};)]",
        symbol_chars: "#-.@_$|%",
        defuns: &[
            "rule_set",
            "mixin_statement",
            "function_statement",
            "keyframes_statement",
            "keyframe_block",
        ],
    },
    Language {
        lang: Lang::Astro,
        name: "astro",
        mode_name: "Astro",
        files: &["*.astro"],
        interpreters: &[],
        cookies: &["astro", "astro-ts"],
        grammar: grammar!(tree_sitter_astro_next),
        comment_start: Some("<!-- "),
        comment_end: " -->",
        indent: IndentStrategy::Rules,
        indent_offset: 2,
        tabs: None,
        electric: "\n}>",
        symbol_chars: "$%&*+-./:=_|",
        defuns: &["frontmatter", "element", "script_element", "style_element"],
    },
    Language {
        lang: Lang::Prisma,
        name: "prisma",
        mode_name: "Prisma",
        files: &["*.prisma"],
        interpreters: &[],
        cookies: &["prisma", "prisma-ts"],
        grammar: grammar!(tree_sitter_prisma_io),
        comment_start: Some("// "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 2,
        tabs: Some(false),
        electric: "\n}])",
        symbol_chars: "_@",
        defuns: &[
            "datasource_declaration",
            "generator_declaration",
            "model_declaration",
            "enum_declaration",
            "type_declaration",
            "view_declaration",
        ],
    },
    Language {
        lang: Lang::Latex,
        name: "latex",
        mode_name: "LaTeX",
        files: &[
            "*.tex", "*.TeX", "*.ltx", "*.sty", "*.cls", "*.clo", "*.dtx", "*.ins",
        ],
        interpreters: &[],
        cookies: &["latex", "latex-ts", "tex"],
        grammar: grammar!(codebook_tree_sitter_latex),
        comment_start: Some("% "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 2,
        tabs: Some(false),
        electric: "\n}]",
        symbol_chars: "_@:",
        defuns: &[
            "part",
            "chapter",
            "section",
            "subsection",
            "subsubsection",
            "paragraph",
            "subparagraph",
            "generic_environment",
            "math_environment",
            "new_command_definition",
            "environment_definition",
            "theorem_definition",
        ],
    },
    Language {
        lang: Lang::Typst,
        name: "typst",
        mode_name: "Typst",
        files: &["*.typ"],
        interpreters: &[],
        cookies: &["typst", "typst-ts"],
        grammar: grammar!(codebook_tree_sitter_typst),
        comment_start: Some("// "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 2,
        tabs: Some(false),
        electric: "\n}])",
        symbol_chars: "_-",
        defuns: &["section", "heading", "code", "let", "show", "set"],
    },
    Language {
        lang: Lang::Haskell,
        name: "haskell",
        mode_name: "Haskell",
        files: &["*.hs", "*.hs-boot", "*.hsig", "*.hsc"],
        interpreters: &["runhaskell", "runghc"],
        cookies: &["haskell", "haskell-ts"],
        grammar: grammar!(tree_sitter_haskell),
        comment_start: Some("-- "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 2,
        tabs: Some(false),
        electric: "\n}])",
        symbol_chars: "_'",
        defuns: &[
            "function",
            "bind",
            "data_type",
            "newtype",
            "type_synonym",
            "class",
            "instance",
            "type_family",
            "data_family",
            "pattern_synonym",
            "foreign_import",
        ],
    },
    Language {
        lang: Lang::Ocaml,
        name: "ocaml",
        mode_name: "OCaml",
        files: &["*.ml"],
        interpreters: &["ocaml"],
        cookies: &["ocaml", "ocaml-ts", "tuareg", "caml"],
        grammar: ocaml,
        comment_start: Some("(* "),
        comment_end: " *)",
        indent: IndentStrategy::Rules,
        indent_offset: 2,
        tabs: Some(false),
        electric: "\n}])",
        symbol_chars: "_'",
        defuns: OCAML_DEFUNS,
    },
    Language {
        lang: Lang::OcamlInterface,
        name: "ocaml-interface",
        mode_name: "OCaml[MLI]",
        files: &["*.mli"],
        interpreters: &[],
        cookies: &["ocaml-interface", "ocaml-interface-ts"],
        grammar: ocaml_interface,
        comment_start: Some("(* "),
        comment_end: " *)",
        indent: IndentStrategy::Rules,
        indent_offset: 2,
        tabs: Some(false),
        electric: "\n}])",
        symbol_chars: "_'",
        defuns: OCAML_DEFUNS,
    },
    Language {
        lang: Lang::Clojure,
        name: "clojure",
        mode_name: "Clojure",
        files: &["*.clj", "*.cljs", "*.cljc", "*.edn", "*.bb"],
        interpreters: &["bb", "clojure", "clj"],
        cookies: &["clojure", "clojure-ts", "clojurescript", "clojurec"],
        grammar: grammar!(tree_sitter_clojure_orchard),
        comment_start: Some(";; "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 2,
        tabs: Some(false),
        electric: "\n}])",
        symbol_chars: "_-+*/!?<>=.:&$%",
        defuns: &["list_lit"],
    },
    Language {
        lang: Lang::Erlang,
        name: "erlang",
        mode_name: "Erlang",
        files: &["*.erl", "*.hrl", "*.escript"],
        interpreters: &["escript"],
        cookies: &["erlang", "erlang-ts"],
        grammar: grammar!(tree_sitter_erlang),
        comment_start: Some("% "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 4,
        tabs: Some(false),
        electric: "\n}])",
        symbol_chars: "_@",
        defuns: &[
            "fun_decl",
            "record_decl",
            "type_alias",
            "opaque",
            "nominal",
            "spec",
            "callback",
            "pp_define",
        ],
    },
    Language {
        lang: Lang::Gleam,
        name: "gleam",
        mode_name: "Gleam",
        files: &["*.gleam"],
        interpreters: &[],
        cookies: &["gleam", "gleam-ts"],
        grammar: grammar!(tree_sitter_gleam),
        comment_start: Some("// "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 2,
        tabs: Some(false),
        electric: "\n}])",
        symbol_chars: "_",
        defuns: &[
            "function",
            "external_function",
            "type_definition",
            "type_alias",
            "external_type",
            "constant",
        ],
    },
    Language {
        lang: Lang::Fish,
        name: "fish",
        mode_name: "Fish",
        files: &["*.fish"],
        interpreters: &["fish"],
        cookies: &["fish", "fish-ts"],
        grammar: grammar!(tree_sitter_fish),
        comment_start: Some("# "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 4,
        tabs: Some(false),
        electric: "\n}])",
        symbol_chars: "_-",
        defuns: &["function_definition"],
    },
    Language {
        lang: Lang::Nu,
        name: "nu",
        mode_name: "Nushell",
        files: &["*.nu"],
        interpreters: &["nu"],
        cookies: &["nu", "nu-ts", "nushell", "nushell-ts"],
        grammar: grammar!(tree_sitter_nu),
        comment_start: Some("# "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 4,
        tabs: Some(false),
        electric: "\n}])",
        symbol_chars: "_-",
        defuns: &[
            "decl_def",
            "decl_extern",
            "decl_alias",
            "decl_module",
            "decl_type",
            "decl_export",
        ],
    },
    Language {
        lang: Lang::Odin,
        name: "odin",
        mode_name: "Odin",
        files: &["*.odin"],
        interpreters: &[],
        cookies: &["odin", "odin-ts"],
        grammar: grammar!(tree_sitter_odin),
        comment_start: Some("// "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 8,
        tabs: Some(true),
        electric: "\n}])",
        symbol_chars: "_",
        defuns: &[
            "procedure_declaration",
            "overloaded_procedure_declaration",
            "struct_declaration",
            "enum_declaration",
            "union_declaration",
            "bit_field_declaration",
            "foreign_block",
        ],
    },
    Language {
        lang: Lang::Glsl,
        name: "glsl",
        mode_name: "GLSL",
        files: &[
            "*.glsl", "*.vert", "*.frag", "*.geom", "*.tesc", "*.tese", "*.comp", "*.rgen",
            "*.rmiss", "*.rchit", "*.rahit", "*.rint", "*.rcall", "*.mesh", "*.task",
        ],
        interpreters: &[],
        cookies: &["glsl", "glsl-ts"],
        grammar: glsl,
        comment_start: Some("// "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 4,
        tabs: Some(false),
        electric: "\n{}():;,#",
        symbol_chars: "_",
        defuns: &[
            "function_definition",
            "struct_specifier",
            "union_specifier",
            "enum_specifier",
            "type_definition",
        ],
    },
    Language {
        lang: Lang::Wgsl,
        name: "wgsl",
        mode_name: "WGSL",
        files: &["*.wgsl", "*.wesl"],
        interpreters: &[],
        cookies: &["wgsl", "wgsl-ts", "wesl"],
        grammar: grammar!(tree_sitter_wesl),
        comment_start: Some("// "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 4,
        tabs: Some(false),
        electric: "\n}])",
        symbol_chars: "_",
        defuns: &[
            "function_decl",
            "struct_decl",
            "type_alias_decl",
            "global_variable_decl",
            "global_value_decl",
        ],
    },
    Language {
        lang: Lang::Cue,
        name: "cue",
        mode_name: "CUE",
        files: &["*.cue"],
        interpreters: &[],
        cookies: &["cue", "cue-ts"],
        grammar: grammar!(tree_sitter_cue),
        comment_start: Some("// "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 8,
        tabs: Some(true),
        electric: "\n}])",
        symbol_chars: "_#$",
        defuns: &["field", "let_clause", "function"],
    },
    Language {
        lang: Lang::Rego,
        name: "rego",
        mode_name: "Rego",
        files: &["*.rego"],
        interpreters: &[],
        cookies: &["rego", "rego-ts"],
        grammar: grammar!(tree_sitter_rego),
        comment_start: Some("# "),
        comment_end: "",
        indent: IndentStrategy::Rules,
        indent_offset: 8,
        tabs: Some(true),
        electric: "\n}])",
        symbol_chars: "_",
        defuns: &["rule"],
    },
];

impl Lang {
    /// Modes using SGML syntax for tag motion, comments and filling.
    pub fn is_markup(self) -> bool {
        matches!(
            self,
            Self::Html
                | Self::Mhtml
                | Self::Xml
                | Self::Astro
                | Self::Heex
                | Self::Erb
                | Self::Vue
                | Self::Svelte
        )
    }

    /// Pages can have embedded trees with ranges in the same buffer.
    pub fn is_page(self) -> bool {
        matches!(
            self,
            Self::Mhtml
                | Self::Php
                | Self::Erb
                | Self::Vue
                | Self::Svelte
                | Self::Astro
                | Self::Heex
        )
    }
    pub fn info(self) -> &'static Language {
        LANGUAGES
            .iter()
            .find(|l| l.lang == self)
            .expect("every Lang is in LANGUAGES")
    }

    pub fn from_name(name: &str) -> Option<Lang> {
        LANGUAGES.iter().find(|l| l.name == name).map(|l| l.lang)
    }

    pub fn grammar(self) -> tree_sitter::Language {
        (self.info().grammar)()
    }
}

/// Elixir definitions are ordinary calls in the grammar. Inspect the
/// target, so an invocation in a function body never counts as a defun.
pub(crate) fn elixir_definition(text: &noel_text::Text, n: tree_sitter::Node) -> bool {
    n.kind() == "call"
        && n.child_by_field_name("target").is_some_and(|target| {
            target.kind() == "identifier"
                && target.byte_range().len() <= 16
                && matches!(
                    text.slice_string(target.byte_range()).as_str(),
                    "def"
                        | "defp"
                        | "defmacro"
                        | "defmacrop"
                        | "defmodule"
                        | "defn"
                        | "defnp"
                        | "defoverridable"
                        | "defprotocol"
                        | "defimpl"
                        | "defdelegate"
                        | "defstruct"
                        | "defexception"
                        | "defguard"
                        | "defguardp"
                        | "describe"
                        | "test"
                )
        })
}

/// What a file's mode is: a language, or text mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Detected {
    Lang(Lang),
    Text,
}

impl Detected {
    pub fn lang(self) -> Option<Lang> {
        match self {
            Detected::Lang(l) => Some(l),
            Detected::Text => None,
        }
    }
}

/// The language of a file, from its text and its name, in the order the
/// oracle Emacs's `set-auto-mode` uses: a `-*- mode: NAME -*-` cookie on
/// the first line, then a `#!` interpreter there, then the file name
/// (the last matching pattern), and for a name no pattern has, how the
/// text begins ([`html_magic`]). `text` is the file's, or as much of its
/// start as is at hand: the first line is enough for all but a `*.h`
/// file, which is C++ rather than C when its text says so
/// ([`cpp_header`]), and a file that may be HTML by its beginning.
pub fn detect(path: &Path, text: &str) -> Detected {
    let first_line = text.lines().next().unwrap_or("");
    if let Some(mode) = mode_cookie(first_line) {
        if matches!(mode.as_str(), "text" | "fundamental") {
            return Detected::Text;
        }
        if let Some(l) = LANGUAGES
            .iter()
            .find(|l| l.cookies.contains(&mode.as_str()))
        {
            return Detected::Lang(l.lang);
        }
    }
    if let Some(interp) = interpreter(first_line)
        && let Some(l) = LANGUAGES
            .iter()
            .find(|l| l.interpreters.contains(&interp.as_str()))
    {
        return Detected::Lang(l.lang);
    }
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return Detected::Text;
    };
    let lang = LANGUAGES
        .iter()
        .rev()
        .find(|l| l.files.iter().any(|p| pattern_matches(p, path, name)))
        .map(|l| l.lang);
    match lang {
        Some(Lang::C) if name.ends_with(".h") && cpp_header(text) => Detected::Lang(Lang::Cpp),
        Some(l) => Detected::Lang(l),
        None if html_file_suffix(name) => Detected::Lang(Lang::Mhtml),
        // Emacs has more names than noel has languages, and looks at
        // the text only for a name it has no mode for.
        None if !OTHER_MODES.iter().any(|p| name_matches(p, name)) && html_magic(text) => {
            Detected::Lang(Lang::Mhtml)
        }
        None => Detected::Text,
    }
}

/// File names the oracle Emacs's `auto-mode-alist` has a mode for and
/// noel has no language for: text-mode's, nxml-mode's, org-mode's,
/// and so on. They are text here whatever they begin with,
/// as `mail.txt` and `page.xml` aren't HTML to Emacs for starting with a
/// doctype. These are the names by their suffixes; Emacs's patterns for
/// whole names and directories (`/etc/hosts`, `.gitconfig`) are left
/// out, as files that don't start as a page does.
const OTHER_MODES: &[&str] = &[
    // Text and documents.
    "*.txt",
    "*.text",
    "*.article",
    "*.letter",
    "*.org",
    "*.rst",
    "*.rest",
    "*.bbl",
    "*.bib",
    "*.bst",
    "*.texinfo",
    "*.texi",
    "*.txi",
    "*.man",
    "*.mm",
    "*.me",
    "*.ms",
    "*.mss",
    "*.1",
    "*.2",
    "*.3",
    "*.4",
    "*.5",
    "*.6",
    "*.7",
    "*.8",
    "*.9",
    "*.ps",
    "*.eps",
    // XML and SGML (not claimed by xml-ts-mode).
    "*.svgz",
    "*.sgml",
    "*.sgm",
    "*.dtd",
    "*.dsl",
    "*.dsssl",
    // Languages.
    "*.el",
    "*.eld",
    "*.scm",
    "*.sls",
    "*.sld",
    "*.stk",
    "*.ss",
    "*.sch",
    "*.oak",
    "*.l",
    "*.lsp",
    "*.lisp",
    "*.asd",
    "*.f",
    "*.F",
    "*.for",
    "*.f90",
    "*.f95",
    "*.f03",
    "*.f08",
    "*.p",
    "*.pas",
    "*.dpr",
    "*.pl",
    "*.pm",
    "*.perl",
    "*.pod",
    "*.al",
    "*.awk",
    "*.m",
    "*.tcl",
    "*.itcl",
    "*.exp",
    "*.itk",
    "*.icn",
    "*.sim",
    "*.prolog",
    "*.vhd",
    "*.vhdl",
    "*.v",
    "*.vh",
    "*.sv",
    "*.svh",
    "*.idl",
    "*.pike",
    "*.pmod",
    "*.lpc",
    "*.ulpc",
    "*.vr",
    "*.vrh",
    "*.vri",
    "*.bat",
    "*.cmd",
    "*.asm",
    "*.s",
    "*.S",
    "*.ld",
    "*.lds",
    "*.ldi",
    "*.xs",
    "*.g",
    "*.g4",
    "*.mod",
    "*.ses",
    "*.by",
    "*.wy",
    "*.erts",
    "*.srt",
    "*.mixal",
    "*.gcov",
    "*.com",
    "*.less",
    "*.har",
    "*.jsm",
    "*.m4",
    "*.mc",
    "*.mf",
    "*.mp",
    "*.spec",
    "*.mspec",
    "*.siv",
    "*.sieve",
    "*.zone",
    "*.soa",
    "*.asn",
    "*.mib",
    "*.smi",
    // Configuration.
    "*.ini",
    "*.lst",
    "*.reg",
    "*.sys",
    "*.la",
    "*.ppd",
    "*.properties",
    "*.desktop",
    "*.conf",
    "*.cfg",
    "*.cf",
    "*.config",
    "*.ad",
];

/// Language-suffixed HTML files such as `index.html.en`, matching Emacs's
/// `auto-mode-alist` pattern `\\.[sx]?html?\\(\\.[a-zA-Z_]+\\)?\\'`.
fn html_file_suffix(name: &str) -> bool {
    let Some((stem, suffix)) = name.rsplit_once('.') else {
        return false;
    };
    if suffix.is_empty() || !suffix.bytes().all(|b| b.is_ascii_alphabetic() || b == b'_') {
        return false;
    }
    [".html", ".htm", ".shtml", ".shtm", ".xhtml", ".xhtm"]
        .iter()
        .any(|ext| stem.len() > ext.len() && stem.ends_with(ext))
}

/// Whether `text` begins as an HTML page does, for a file whose name no
/// pattern has: what the two entries of Emacs's
/// `magic-fallback-mode-alist` for `mhtml-mode` match. They are matched
/// at the very start of the text, with case mattering except where
/// noted, and within its first 4000 characters
/// (`magic-mode-regexp-match-limit`):
///
/// - `<!doctype html`, in either case and with blanks between the words;
/// - or `<html`, in either case, after blanks, and before that
///   an `<?xml ...>` declaration, comments, and a `<!DOCTYPE ...>` in
///   capitals, each of them optional.
///
/// So neither blanks before a lowercase doctype nor other elements
/// before `<html` make a page of it.
fn html_magic(text: &str) -> bool {
    let limit = text.char_indices().nth(4000).map_or(text.len(), |(i, _)| i);
    let text = &text[..limit];
    fn blanks(s: &str) -> &str {
        s.trim_start_matches([' ', '\t', '\r', '\n'])
    }
    // The word `word` in either case, and what follows it.
    fn word<'a>(s: &'a str, word: &str) -> Option<&'a str> {
        let (head, rest) = s.split_at_checked(word.len())?;
        head.eq_ignore_ascii_case(word).then_some(rest)
    }
    // What follows the comments at the start of `s`, each `!--`, then
    // text with no two dashes together, then `-->`, blanks and `<`.
    fn comments(mut s: &str) -> &str {
        while let Some(body) = s.strip_prefix("!--") {
            let Some(end) = body.find("--") else {
                break;
            };
            let Some(rest) = body[end..].strip_prefix("-->") else {
                break;
            };
            let Some(rest) = blanks(rest).strip_prefix('<') else {
                break;
            };
            s = rest;
        }
        s
    }

    if let Some(rest) = text.strip_prefix("<!").and_then(|s| word(s, "doctype"))
        && blanks(rest).len() < rest.len()
        && word(blanks(rest), "html").is_some()
    {
        return true;
    }
    let mut s = text;
    if let Some(rest) = s.strip_prefix("<?xml")
        && blanks(rest).len() < rest.len()
        && let Some(end) = rest.find('>')
    {
        s = &rest[end + 1..];
    }
    let Some(s) = blanks(s).strip_prefix('<') else {
        return false;
    };
    let mut s = comments(s);
    if let Some(rest) = s.strip_prefix("!DOCTYPE") {
        if blanks(rest).len() == rest.len() {
            return false;
        }
        let Some(end) = rest.find('>') else {
            return false;
        };
        let Some(rest) = blanks(&rest[end + 1..]).strip_prefix('<') else {
            return false;
        };
        s = comments(blanks(rest));
    }
    word(s, "html").is_some()
}

/// Whether a header's text reads as C++, as the oracle Emacs's
/// `c-or-c++-mode` decides it for a `*.h` file: one of its first 50,000
/// characters' lines starts, after blanks, with `using namespace`,
/// `using NAME::` or `using NAME =`; with `namespace`, perhaps `inline`
/// and perhaps named, and its `{`; with `class NAME` and then `:`, `{`,
/// `;` or the line's end, `final` allowed between; with `struct NAME`
/// and a `:`, or `final` and one of those; with `template <...>`; or
/// with `#include` of one of nine of the standard library's headers.
/// Whatever the letters' case, as Emacs searches.
pub fn cpp_header(text: &str) -> bool {
    const HEADERS: &[&str] = &[
        "string",
        "string_view",
        "iostream",
        "map",
        "unordered_map",
        "set",
        "unordered_set",
        "vector",
        "tuple",
    ];
    let end = text
        .char_indices()
        .nth(50_000)
        .map_or(text.len(), |(i, _)| i);
    let b = &text.as_bytes()[..end];
    let at = |i: usize| b.get(i).copied();
    let blanks = |mut i: usize| {
        while matches!(at(i), Some(b' ' | b'\t')) {
            i += 1;
        }
        i
    };
    // Past at least one blank.
    let gap = |i: usize| Some(blanks(i)).filter(|&j| j > i);
    let word = |i: usize, w: &str| {
        b.get(i..i + w.len())
            .is_some_and(|s| s.eq_ignore_ascii_case(w.as_bytes()))
            .then_some(i + w.len())
    };
    let id = |i: usize| {
        if !at(i).is_some_and(|c| c.is_ascii_alphabetic() || c == b'_') {
            return None;
        }
        let mut j = i + 1;
        while at(j).is_some_and(|c| c.is_ascii_alphanumeric() || c == b'_') {
            j += 1;
        }
        Some(j)
    };
    let one_of = |i: usize, set: &[u8]| at(i).is_some_and(|c| set.contains(&c));
    let using = |i: usize| {
        let Some(i) = word(i, "using").and_then(gap) else {
            return false;
        };
        word(i, "namespace").and_then(gap).is_some()
            || id(i).is_some_and(|j| word(j, "::").is_some() || at(blanks(j)) == Some(b'='))
    };
    let namespace = |i: usize| {
        let i = word(i, "inline").and_then(gap).unwrap_or(i);
        let Some(i) = word(i, "namespace") else {
            return false;
        };
        let named = gap(i).and_then(|mut j| {
            while let Some(k) = id(j).and_then(|k| word(k, "::")) {
                j = k;
            }
            id(j)
        });
        named.is_some_and(|j| at(blanks(j)) == Some(b'{')) || at(blanks(i)) == Some(b'{')
    };
    let class = |i: usize| {
        let Some(j) = word(i, "class").and_then(gap).and_then(id) else {
            return false;
        };
        let ends = |j: usize| one_of(blanks(j), b":{;\n");
        gap(j).and_then(|k| word(k, "final")).is_some_and(ends) || ends(j)
    };
    let structure = |i: usize| {
        let Some(j) = word(i, "struct").and_then(gap).and_then(id) else {
            return false;
        };
        gap(j)
            .and_then(|k| word(k, "final"))
            .is_some_and(|k| one_of(blanks(k), b":{\n"))
            || at(blanks(j)) == Some(b':')
    };
    let template = |i: usize| {
        let Some(j) = word(i, "template").map(blanks).and_then(|j| word(j, "<")) else {
            return false;
        };
        b[j..]
            .iter()
            .take_while(|&&c| c != b'\n')
            .any(|&c| c == b'>')
    };
    let include = |i: usize| {
        let Some(j) = word(i, "#include").map(blanks).and_then(|j| word(j, "<")) else {
            return false;
        };
        HEADERS
            .iter()
            .any(|h| word(j, h).is_some_and(|k| at(k) == Some(b'>')))
    };
    let mut line = 0;
    loop {
        let i = blanks(line);
        if using(i) || namespace(i) || class(i) || structure(i) || template(i) || include(i) {
            return true;
        }
        match b[line..].iter().position(|&c| c == b'\n') {
            Some(n) => line += n + 1,
            None => return false,
        }
    }
}

/// Whether `path`, whose file name is `name`, matches `pattern`: an exact
/// name, `*` and a suffix, or a prefix and `*` (`Dockerfile.*`), and with
/// a directory before it (`queries/*.scm`), under a directory of that
/// name.
fn pattern_matches(pattern: &str, path: &Path, name: &str) -> bool {
    if let Some((dir, pattern)) = pattern.split_once('/') {
        let under = path
            .parent()
            .is_some_and(|d| d.components().any(|c| c.as_os_str() == dir));
        return under && name_matches(pattern, name);
    }
    name_matches(pattern, name)
}

fn name_matches(pattern: &str, name: &str) -> bool {
    if let Some(suffix) = pattern.strip_prefix('*') {
        return name.len() > suffix.len() && name.ends_with(suffix);
    }
    if let Some(prefix) = pattern.strip_suffix('*') {
        return name.len() > prefix.len() && name.starts_with(prefix);
    }
    name == pattern
}

/// The mode named by a `-*- mode: NAME -*-` or `-*- NAME -*-` cookie on
/// the first line, lowercased and without `-mode`.
fn mode_cookie(line: &str) -> Option<String> {
    let start = line.find("-*-")? + 3;
    let end = start + line[start..].find("-*-")?;
    let inner = line[start..end].trim();
    let mode = if inner.contains(':') {
        inner.split(';').find_map(|part| {
            let (k, v) = part.split_once(':')?;
            k.trim().eq_ignore_ascii_case("mode").then(|| v.trim())
        })?
    } else {
        inner
    };
    let mode = mode.to_ascii_lowercase();
    Some(mode.strip_suffix("-mode").unwrap_or(&mode).to_string())
}

/// The interpreter on a `#!` line, without its directory or a version
/// suffix: `#!/usr/bin/env -S python3 -u` gives `python3`.
fn interpreter(line: &str) -> Option<String> {
    let rest = line.strip_prefix("#!")?;
    let mut words = rest.split_whitespace();
    let mut prog = words.next()?.rsplit('/').next()?;
    if prog == "env" {
        prog = words.find(|w| !w.starts_with('-'))?;
    }
    // Ruby and PHP executables may have a version in their name.
    for name in ["ruby", "jruby", "php"] {
        if let Some(version) = prog.strip_prefix(name) {
            let version = if name == "php" {
                version.strip_prefix('-').unwrap_or(version)
            } else {
                version
            };
            if version.starts_with(|c: char| c.is_ascii_digit())
                && version.bytes().all(|c| c.is_ascii_digit() || c == b'.')
            {
                return Some(name.to_string());
            }
        }
    }
    Some(prog.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(name: &str, first: &str) -> Option<Lang> {
        detect(Path::new(name), first).lang()
    }

    #[test]
    fn every_grammar_parses() {
        for l in LANGUAGES {
            let mut p = tree_sitter::Parser::new();
            p.set_language(&l.lang.grammar()).unwrap();
            assert!(p.parse("x\n", None).is_some(), "{}", l.name);
            assert_eq!(Lang::from_name(l.name), Some(l.lang));
            assert_eq!(l.lang.info().name, l.name);
        }
    }

    #[test]
    fn vendored_grammars_load_and_parse() {
        for (lang, src) in [
            (Lang::Dockerfile, "FROM alpine\nRUN echo hi\n"),
            (Lang::GoMod, "module example.com/m\n\ngo 1.24\n"),
            (Lang::GoWork, "go 1.24\n\nuse .\n"),
            (Lang::Just, "build:\n    cargo build\n"),
            (Lang::Sql, "SELECT a FROM t;\n"),
            (Lang::TextProto, "name: \"x\"\ninner { n: 1.5f }\n"),
        ] {
            let grammar = lang.grammar();
            assert_eq!(grammar.abi_version(), 15, "{lang:?}");
            let mut p = tree_sitter::Parser::new();
            p.set_language(&grammar).unwrap();
            let tree = p.parse(src, None).unwrap();
            assert!(!tree.root_node().has_error(), "{src}");
        }
    }

    // Emacs has no file associations for these JSON and TOML names.
    // Use the same Bash grammar for .zshrc as for a zsh shebang.
    #[test]
    fn additional_file_associations() {
        for name in ["log.jsonl", "data.ndjson", "settings.jsonc"] {
            assert_eq!(d(name, ""), Some(Lang::Json));
        }
        assert_eq!(d("project/Cargo.lock", ""), Some(Lang::Toml));
        assert_eq!(d("yarn.lock", ""), None);
        assert_eq!(d("home/.zshrc", ""), Some(Lang::Bash));
        assert_eq!(d("home/.zshrc", "# -*- text -*-"), None);
        let mut parser = tree_sitter::Parser::new();
        parser.set_language(&Lang::Json.grammar()).unwrap();
        let tree = parser
            .parse("// items\n{\"id\":1}\n{\"id\":2}\n", None)
            .unwrap();
        assert!(!tree.root_node().has_error());
        assert_eq!(tree.root_node().named_child_count(), 3);
    }

    #[test]
    fn scripts_and_templates() {
        for (lang, files, interpreter) in [
            (
                Lang::Ruby,
                &["t.rb", "Gemfile", "Rakefile", "app.gemspec"][..],
                "ruby3.2",
            ),
            (
                Lang::Php,
                &["t.php", "index.phtml", "a.inc", ".php_cs.dist"],
                "php-8.2",
            ),
            (Lang::Elixir, &["t.ex", "test.exs", "mix.lock"], "elixir"),
        ] {
            for file in files {
                assert_eq!(d(file, ""), Some(lang), "{file}");
            }
            assert_eq!(
                d("run.sh", &format!("#!/usr/bin/env {interpreter}")),
                Some(lang)
            );
        }
        for name in ["page.html.heex", "app.eex", "layout.leex"] {
            assert_eq!(d(name, "<html>"), Some(Lang::Heex));
        }
        assert_eq!(d("x.php", "# -*- ruby-ts-mode -*-"), Some(Lang::Ruby));
        assert_eq!(d("view", "<!-- -*- mode: heex -*- -->"), Some(Lang::Heex));
        for (file, lang) in [
            ("a.erb", Lang::Erb),
            ("index.html.erb", Lang::Erb),
            ("App.vue", Lang::Vue),
            ("+page.svelte", Lang::Svelte),
        ] {
            assert_eq!(d(file, "<html>"), Some(lang));
            assert_eq!(
                d(
                    "view",
                    &format!("<!-- -*- mode: {}-ts -*- -->", lang.info().name)
                ),
                Some(lang)
            );
        }
    }

    #[test]
    fn detection_follows_set_auto_mode() {
        assert_eq!(d("main.go", ""), Some(Lang::Go));
        assert_eq!(d("BUILD", ""), Some(Lang::Starlark));
        assert_eq!(d("third_party/zlib.BUILD", ""), Some(Lang::Starlark));
        // The oracle Emacs opens `*.star` in fundamental-mode, so no
        // oracle case can check this.
        assert_eq!(d("loop.star", ""), Some(Lang::Starlark));
        // Nor `BUCK`, Buck's build file.
        assert_eq!(d("app/BUCK", ""), Some(Lang::Starlark));
        assert_eq!(d("BUCK.md", ""), Some(Lang::Markdown));
        assert_eq!(d("x.tsx", ""), Some(Lang::Tsx));
        assert_eq!(d("main.tf", ""), Some(Lang::Terraform));
        assert_eq!(d("x.hcl", ""), Some(Lang::Hcl));
        // A Nomad job, as the author's hcl-mode opens it.
        assert_eq!(d("jobs/web.nomad", ""), Some(Lang::Hcl));
        assert_eq!(d("Makefile", ""), Some(Lang::Make));
        assert_eq!(d("notes.txt", ""), None);
        assert_eq!(d("COMMIT_EDITMSG", ""), None);
        // As in the oracle Emacs, the interpreter beats the file name and the
        // cookie beats both.
        assert_eq!(d("x.py", "#!/bin/bash"), Some(Lang::Bash));
        assert_eq!(d("run", "#!/usr/bin/env -S python3 -u"), Some(Lang::Python));
        assert_eq!(d("y.sh", "# -*- mode: python -*-"), Some(Lang::Python));
        assert_eq!(d("y.sh", "# -*- Python -*-"), Some(Lang::Python));
        assert_eq!(d("y.rs", "// -*- mode: text; fill-column: 70 -*-"), None);
    }

    /// A `*.h` file is C++ when it reads as C++, as the oracle Emacs's
    /// `c-or-c++-mode` has it; each of these was opened there.
    #[test]
    fn a_header_is_cpp_by_what_it_holds() {
        for text in [
            "  class Foo\n{\n};\n",
            "class Foo final {\n",
            "CLASS Foo;\n",
            "struct Foo : Bar {\n};\n",
            "typedef struct x x;\nstruct x:\n",
            "struct Foo final\n{};\n",
            "#include <string>\n",
            "using namespace std;\n",
            "using x = int;\n",
            "using std::vector;\n",
            "namespace {\n}\n",
            "inline namespace a::b {\n}\n",
            "template <typename T> T f();\n",
            "template<T>\n",
        ] {
            assert_eq!(d("a.h", text), Some(Lang::Cpp), "{text:?}");
            // Only a header is looked into.
            assert_eq!(d("a.c", text), Some(Lang::C), "{text:?}");
        }
        for text in [
            "",
            "int x;\n",
            "struct Foo {\n};\n",
            "#include <stdio.h>\n",
            "// class Foo;\nint x;\n",
            "extern \"C\" {\n",
            // Nothing ends the line after the name.
            "class Foo",
            "namespace foo\n{\n}\n",
        ] {
            assert_eq!(d("a.h", text), Some(Lang::C), "{text:?}");
        }
        // Past the first 50,000 characters it isn't looked for.
        let late = format!("{}class Foo;\n", "int x;\n".repeat(8000));
        assert_eq!(d("a.h", &late), Some(Lang::C));
        let early = format!("{}class Foo;\n", "int x;\n".repeat(7000));
        assert_eq!(d("a.h", &early), Some(Lang::Cpp));
    }

    #[test]
    fn detects_the_vendored_languages() {
        for name in [
            "Dockerfile",
            "Dockerfile.dev",
            "app.dockerfile",
            "Containerfile",
        ] {
            assert_eq!(d(name, ""), Some(Lang::Dockerfile), "{name}");
        }
        assert_eq!(d("go.mod", ""), Some(Lang::GoMod));
        assert_eq!(d("go.work", ""), Some(Lang::GoWork));
        assert_eq!(d("go.work.sum", ""), None);
        assert_eq!(d("go.sum", ""), None);
        assert_eq!(
            d("notes", "// -*- mode: go-work-ts -*-"),
            Some(Lang::GoWork)
        );
        for name in ["justfile", "Justfile", ".justfile", "build.just"] {
            assert_eq!(d(name, ""), Some(Lang::Just), "{name}");
        }
        assert_eq!(
            d("tasks", "#!/usr/bin/env -S just --justfile"),
            Some(Lang::Just)
        );
        for name in ["a.textproto", "a.txtpb", "a.textpb", "a.pbtxt"] {
            assert_eq!(d(name, ""), Some(Lang::TextProto), "{name}");
        }
        assert_eq!(d("a.proto", ""), Some(Lang::Proto));
        assert_eq!(
            d("config", "# -*- mode: textproto -*-"),
            Some(Lang::TextProto)
        );
        // A query is a `*.scm` file under a `queries` directory, however
        // deep; any other is Scheme, which has no mode.
        for name in [
            "queries/highlights.scm",
            "runtime/queries/go/highlights.scm",
            "/home/a/.config/noel/queries/rust/indents.scm",
        ] {
            assert_eq!(d(name, ""), Some(Lang::Query), "{name}");
        }
        assert_eq!(d("highlights.scm", ""), None);
        assert_eq!(d("queries.scm", ""), None);
        assert_eq!(d("queries/notes.txt", ""), None);
        assert_eq!(d("a.scm", "; -*- mode: ts-query -*-"), Some(Lang::Query));
        // CMake: a directory's CMakeLists.txt and any `*.cmake`, not
        // other text files.
        assert_eq!(d("src/CMakeLists.txt", ""), Some(Lang::Cmake));
        assert_eq!(d("cmake/FindFoo.cmake", ""), Some(Lang::Cmake));
        assert_eq!(d("CMakeCache.txt", ""), None);
        // C++ by its name, and by a cookie.
        for name in [
            "a.cc", "a.hh", "a.cpp", "a.hpp", "a.cxx", "a.hxx", "a.c++", "a.h++", "a.C", "a.H",
            "a.CC", "a.HH", "a.ii",
        ] {
            assert_eq!(d(name, ""), Some(Lang::Cpp), "{name}");
        }
        assert_eq!(d("a.c", ""), Some(Lang::C));
        assert_eq!(d("a.h", "// -*- C++ -*-"), Some(Lang::Cpp));
        assert_eq!(d("a.cc", "/* -*- mode: c -*- */"), Some(Lang::C));
        // Lua: `*.lua`, and a script whose interpreter is `lua` itself,
        // the one name Emacs's `interpreter-mode-alist` has for it.
        assert_eq!(d("lua/plugins/init.lua", ""), Some(Lang::Lua));
        assert_eq!(d("tool", "#!/usr/bin/env lua"), Some(Lang::Lua));
        assert_eq!(d("tool", "#!/usr/bin/luajit"), None);
        assert_eq!(d("a.txt", "-- -*- mode: lua -*-"), Some(Lang::Lua));
        // C#: `*.cs`.
        assert_eq!(d("src/Program.cs", ""), Some(Lang::CSharp));
        assert_eq!(d("a.csx", ""), None);
        // Zig, and its object notation, which is a Zig value.
        assert_eq!(d("src/vsr.zig", ""), Some(Lang::Zig));
        assert_eq!(d("build.zig.zon", ""), Some(Lang::Zig));
        assert_eq!(d("notes", "// -*- mode: zig -*-"), Some(Lang::Zig));
        // Kotlin sources, scripts, Gradle Kotlin DSL, shebangs, and cookies.
        assert_eq!(d("src/Main.kt", ""), Some(Lang::Kotlin));
        assert_eq!(d("build.gradle.kts", ""), Some(Lang::Kotlin));
        assert_eq!(d("script.main.kts", ""), Some(Lang::Kotlin));
        assert_eq!(d("run", "#!/usr/bin/env kotlin"), Some(Lang::Kotlin));
        assert_eq!(d("run", "#!/usr/bin/env kscript"), Some(Lang::Kotlin));
        assert_eq!(d("notes", "// -*- mode: kotlin -*-"), Some(Lang::Kotlin));
        assert_eq!(d("notes", "// -*- kotlin-ts -*-"), Some(Lang::Kotlin));
        for (name, lang) in [
            ("flake.nix", Lang::Nix),
            ("lib/main.dart", Lang::Dart),
            ("Main.scala", Lang::Scala),
            ("build.sbt", Lang::Scala),
            ("example.sc", Lang::Scala),
        ] {
            assert_eq!(d(name, ""), Some(lang));
            assert_eq!(
                d("notes", &format!("-*- mode: {}-ts -*-", lang.info().name)),
                Some(lang)
            );
        }
        assert_eq!(d("run", "#!/usr/bin/env dart"), Some(Lang::Dart));
        assert_eq!(d("run", "#!/usr/bin/env scala-cli"), Some(Lang::Scala));
        // Swift: `*.swift`, `*.swiftinterface`, shebang, and cookies.
        assert_eq!(d("Package.swift", ""), Some(Lang::Swift));
        assert_eq!(d("Sources/App/Main.swift", ""), Some(Lang::Swift));
        assert_eq!(d("Core.swiftinterface", ""), Some(Lang::Swift));
        assert_eq!(d("script", "#!/usr/bin/env swift\n"), Some(Lang::Swift));
        assert_eq!(d("notes", "// -*- mode: swift -*-"), Some(Lang::Swift));
        assert_eq!(d("notes", "// -*- mode: swift-ts -*-"), Some(Lang::Swift));
        // Web modes: CSS, HTML (via cookie), and MHTML (HTML files,
        // language-suffixed HTML files, and HTML magic headers).
        assert_eq!(d("theme.css", ""), Some(Lang::Css));
        assert_eq!(d("notes", "/* -*- mode: css -*- */"), Some(Lang::Css));
        for name in [
            "index.html",
            "page.htm",
            "doc.xhtml",
            "doc.xhtm",
            "inc.shtml",
            "inc.shtm",
            "page.html.en",
            "page.htm.pt_BR",
        ] {
            assert_eq!(d(name, ""), Some(Lang::Mhtml), "{name}");
        }
        assert_eq!(d("page.html.123", ""), None);
        // What a file with no pattern for its name begins with, as the
        // oracle Emacs takes each of these.
        for (text, html) in [
            ("<!DOCTYPE html>\n<html>", true),
            ("<!DOCTYPE html>", true),
            ("<!doctype html>\n", true),
            ("<!doctype\thtml>", true),
            ("<!doctypehtml>", false),
            (" <!doctype html>\n<html>", false),
            ("  <html>\n<body>", true),
            ("<HTML>", true),
            ("<htmlx>", true),
            ("<p>hi</p>\n<html>", false),
            ("<?xml version=\"1.0\"?>\n<html>", true),
            ("<?xml?>\n<html>", false),
            (
                "<!-- a -->\n<!-- b -->\n<!DOCTYPE html>\n<!-- c -->\n<html>",
                true,
            ),
            ("<!DOCTYPE html>\n<!-- c --> <html>", true),
            (
                "<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.0//EN\">\n< html>",
                true,
            ),
            ("<!DOCTYPE svg>\n<svg>", false),
            ("<!-- a -- b -->\n<html>", false),
            ("<!--a--->\n<html>", false),
            ("<!---->\n<html>", true),
            ("<!-- - -->\n<html>", true),
        ] {
            assert_eq!(d("page", text) == Some(Lang::Mhtml), html, "{text:?}");
        }
        // Only the first 4000 characters are looked at.
        let far = |blanks: usize| format!("{}<html>", " ".repeat(blanks));
        assert_eq!(d("page", &far(3995)), Some(Lang::Mhtml));
        assert_eq!(d("page", &far(3996)), None);
        // A name Emacs has no mode for either goes by its beginning, and
        // one it has another mode for doesn't.
        let page = "<!DOCTYPE html>\n<html>\n";
        assert_eq!(d("t.php", page), Some(Lang::Php));
        for name in ["README", "a.tmpl", "a.jsp", "page.bak"] {
            assert_eq!(d(name, page), Some(Lang::Mhtml), "{name}");
        }
        for name in ["mail.txt", "notes.org", "a.conf"] {
            assert_eq!(d(name, page), None, "{name}");
        }
        // Web / data / docs modes: XML/SVG, GraphQL, SCSS, Astro, Prisma, LaTeX, Typst.
        for (name, lang) in [
            ("pom.xml", Lang::Xml),
            ("icon.svg", Lang::Xml),
            ("style.xsl", Lang::Xml),
            ("transform.xslt", Lang::Xml),
            ("schema.xsd", Lang::Xml),
            ("Info.plist", Lang::Xml),
            ("App.csproj", Lang::Xml),
            ("schema.graphql", Lang::Graphql),
            ("query.gql", Lang::Graphql),
            ("types.graphqls", Lang::Graphql),
            ("theme.scss", Lang::Scss),
            ("Page.astro", Lang::Astro),
            ("schema.prisma", Lang::Prisma),
            ("paper.tex", Lang::Latex),
            ("thesis.TeX", Lang::Latex),
            ("macros.sty", Lang::Latex),
            ("article.cls", Lang::Latex),
            ("doc.ltx", Lang::Latex),
            ("pkg.dtx", Lang::Latex),
            ("pkg.ins", Lang::Latex),
            ("report.typ", Lang::Typst),
        ] {
            assert_eq!(d(name, ""), Some(lang), "{name}");
            assert_eq!(d(name, page), Some(lang), "{name} with html header");
        }
        for (cookie, lang) in [
            ("xml", Lang::Xml),
            ("nxml", Lang::Xml),
            ("xml-ts", Lang::Xml),
            ("graphql", Lang::Graphql),
            ("graphql-ts", Lang::Graphql),
            ("scss", Lang::Scss),
            ("scss-ts", Lang::Scss),
            ("astro", Lang::Astro),
            ("astro-ts", Lang::Astro),
            ("prisma", Lang::Prisma),
            ("prisma-ts", Lang::Prisma),
            ("latex", Lang::Latex),
            ("latex-ts", Lang::Latex),
            ("tex", Lang::Latex),
            ("typst", Lang::Typst),
            ("typst-ts", Lang::Typst),
        ] {
            assert_eq!(
                d("notes", &format!("-*- mode: {cookie} -*-")),
                Some(lang),
                "{cookie}"
            );
        }
        // Functional / BEAM / JVM modes: Haskell, OCaml (.ml/.mli), Clojure, Erlang, Gleam.
        for (name, lang) in [
            ("Main.hs", Lang::Haskell),
            ("Types.hs-boot", Lang::Haskell),
            ("Sig.hsig", Lang::Haskell),
            ("Bindings.hsc", Lang::Haskell),
            ("parser.ml", Lang::Ocaml),
            ("parser.mli", Lang::OcamlInterface),
            ("core.clj", Lang::Clojure),
            ("app.cljs", Lang::Clojure),
            ("shared.cljc", Lang::Clojure),
            ("deps.edn", Lang::Clojure),
            ("task.bb", Lang::Clojure),
            ("server.erl", Lang::Erlang),
            ("records.hrl", Lang::Erlang),
            ("cli.escript", Lang::Erlang),
            ("main.gleam", Lang::Gleam),
        ] {
            assert_eq!(d(name, ""), Some(lang), "{name}");
            assert_eq!(d(name, page), Some(lang), "{name} with html header");
        }
        for (shebang, lang) in [
            ("#!/usr/bin/env runhaskell", Lang::Haskell),
            ("#!/usr/bin/env runghc", Lang::Haskell),
            ("#!/usr/bin/env ocaml", Lang::Ocaml),
            ("#!/usr/bin/env bb", Lang::Clojure),
            ("#!/usr/bin/env escript", Lang::Erlang),
        ] {
            assert_eq!(d("script", shebang), Some(lang), "{shebang}");
        }
        for (cookie, lang) in [
            ("haskell", Lang::Haskell),
            ("haskell-ts", Lang::Haskell),
            ("ocaml", Lang::Ocaml),
            ("ocaml-ts", Lang::Ocaml),
            ("tuareg", Lang::Ocaml),
            ("caml", Lang::Ocaml),
            ("ocaml-interface", Lang::OcamlInterface),
            ("ocaml-interface-ts", Lang::OcamlInterface),
            ("clojure", Lang::Clojure),
            ("clojure-ts", Lang::Clojure),
            ("clojurescript", Lang::Clojure),
            ("clojurec", Lang::Clojure),
            ("erlang", Lang::Erlang),
            ("erlang-ts", Lang::Erlang),
            ("gleam", Lang::Gleam),
            ("gleam-ts", Lang::Gleam),
        ] {
            assert_eq!(
                d("notes", &format!("-*- mode: {cookie} -*-")),
                Some(lang),
                "{cookie}"
            );
        }
        // Shell / systems / config modes: Fish, Nushell, Odin, GLSL, WGSL, CUE, Rego.
        for (name, lang) in [
            ("config.fish", Lang::Fish),
            ("env.nu", Lang::Nu),
            ("main.odin", Lang::Odin),
            ("shader.glsl", Lang::Glsl),
            ("pass.vert", Lang::Glsl),
            ("pass.frag", Lang::Glsl),
            ("compute.comp", Lang::Glsl),
            ("shader.wgsl", Lang::Wgsl),
            ("shader.wesl", Lang::Wgsl),
            ("schema.cue", Lang::Cue),
            ("policy.rego", Lang::Rego),
        ] {
            assert_eq!(d(name, ""), Some(lang), "{name}");
            assert_eq!(d(name, page), Some(lang), "{name} with html header");
        }
        for (shebang, lang) in [
            ("#!/usr/bin/env fish", Lang::Fish),
            ("#!/usr/bin/env nu", Lang::Nu),
        ] {
            assert_eq!(d("script", shebang), Some(lang), "{shebang}");
        }
        for (cookie, lang) in [
            ("fish", Lang::Fish),
            ("fish-ts", Lang::Fish),
            ("nu", Lang::Nu),
            ("nu-ts", Lang::Nu),
            ("nushell", Lang::Nu),
            ("nushell-ts", Lang::Nu),
            ("odin", Lang::Odin),
            ("odin-ts", Lang::Odin),
            ("glsl", Lang::Glsl),
            ("glsl-ts", Lang::Glsl),
            ("wgsl", Lang::Wgsl),
            ("wgsl-ts", Lang::Wgsl),
            ("wesl", Lang::Wgsl),
            ("cue", Lang::Cue),
            ("cue-ts", Lang::Cue),
            ("rego", Lang::Rego),
            ("rego-ts", Lang::Rego),
        ] {
            assert_eq!(
                d("notes", &format!("-*- mode: {cookie} -*-")),
                Some(lang),
                "{cookie}"
            );
        }
        assert_eq!(d("notes", "<!-- -*- mode: html -*- -->"), Some(Lang::Html));
        assert_eq!(
            d("notes", "<!-- -*- mode: html-ts -*- -->"),
            Some(Lang::Html)
        );
        assert_eq!(
            d("notes", "<!-- -*- mode: mhtml -*- -->"),
            Some(Lang::Mhtml)
        );
    }
}
