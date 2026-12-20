//! Which servers manage which languages (design §27.1): the rows of
//! eglot's `eglot-server-programs` for noel's languages, in eglot's order.

use noel_syntax::Lang;

/// One row of the table: the languages a server manages, each with the
/// language id eglot gives it if not the one from its mode's name, the
/// Emacs modes eglot's row names (for messages), and the servers to try.
pub struct Row {
    pub langs: &'static [(Lang, Option<&'static str>)],
    pub modes: &'static [&'static str],
    /// Programs and their arguments, the first found on `PATH` used.
    /// More than one is eglot's `eglot-alternatives`.
    pub programs: &'static [&'static [&'static str]],
}

impl Row {
    /// Whether eglot's row lists alternatives, whose missing programs
    /// say `None of ... are valid executables`.
    pub fn alternatives(&self) -> bool {
        self.programs.len() > 1
    }
}

use Lang::*;

pub static ROWS: &[Row] = &[
    Row {
        langs: &[(Rust, None)],
        modes: &["rust-ts-mode", "rust-mode"],
        programs: &[&["rust-analyzer"]],
    },
    Row {
        langs: &[(Cmake, None)],
        modes: &["cmake-mode", "cmake-ts-mode"],
        programs: &[&["neocmakelsp", "stdio"], &["cmake-language-server"]],
    },
    Row {
        langs: &[(Python, None)],
        modes: &["python-mode", "python-ts-mode"],
        programs: &[
            &["rass", "python"],
            &["pylsp"],
            &["pyls"],
            &["basedpyright-langserver", "--stdio"],
            &["pyright-langserver", "--stdio"],
            &["pyrefly", "lsp"],
            &["ty", "server"],
            &["jedi-language-server"],
            &["ruff", "server"],
            &["ruff-lsp"],
        ],
    },
    Row {
        langs: &[(Json, None)],
        modes: &["js-json-mode", "json-mode", "json-ts-mode", "jsonc-mode"],
        programs: &[
            &["vscode-json-language-server", "--stdio"],
            &["vscode-json-languageserver", "--stdio"],
            &["json-languageserver", "--stdio"],
        ],
    },
    Row {
        langs: &[
            (JavaScript, Some("javascript")),
            (Tsx, Some("typescriptreact")),
            (TypeScript, Some("typescript")),
        ],
        modes: &[
            "js-mode",
            "js-ts-mode",
            "tsx-ts-mode",
            "typescript-ts-mode",
            "typescript-mode",
        ],
        // eglot's first alternative is the one string "rass ts", which is
        // looked up as a program's name and so never found.
        programs: &[&["rass ts"], &["typescript-language-server", "--stdio"]],
    },
    Row {
        langs: &[(Bash, None)],
        modes: &["bash-ts-mode", "sh-mode"],
        programs: &[&["bash-language-server", "start"]],
    },
    Row {
        langs: &[(Php, None)],
        modes: &["php-mode", "phps-mode", "php-ts-mode"],
        programs: &[
            &["phpactor", "language-server"],
            &[
                "php",
                "vendor/felixfbecker/language-server/bin/php-language-server.php",
            ],
        ],
    },
    Row {
        langs: &[(C, None), (Cpp, None)],
        modes: &[
            "c-mode",
            "c-ts-mode",
            "c++-mode",
            "c++-ts-mode",
            "objc-mode",
        ],
        programs: &[&["clangd"], &["ccls"]],
    },
    Row {
        langs: &[(Ruby, None)],
        modes: &["ruby-mode", "ruby-ts-mode"],
        // noel speaks LSP over stdio. Use Solargraph's stdio transport
        // in place of eglot's dynamically allocated socket.
        programs: &[&["solargraph", "stdio"], &["ruby-lsp"]],
    },
    Row {
        langs: &[(Go, None), (GoMod, None), (GoWork, None)],
        modes: &[
            "go-mode",
            "go-dot-mod-mode",
            "go-dot-work-mode",
            "go-ts-mode",
            "go-mod-ts-mode",
            "go-work-ts-mode",
        ],
        programs: &[&["gopls"]],
    },
    Row {
        langs: &[(Java, None)],
        modes: &["java-mode", "java-ts-mode"],
        programs: &[&["jdtls"], &["java-language-server"]],
    },
    Row {
        langs: &[(Kotlin, None)],
        modes: &["kotlin-mode", "kotlin-ts-mode"],
        programs: &[&["kotlin-language-server"]],
    },
    Row {
        langs: &[(Dart, None)],
        modes: &["dart-mode", "dart-ts-mode"],
        programs: &[&["dart", "language-server", "--client-id", "emacs.eglot-dart"]],
    },
    Row {
        langs: &[(Vue, None)],
        modes: &["vue-mode", "vue-ts-mode"],
        programs: &[&["vue-language-server", "--stdio"]],
    },
    Row {
        langs: &[(Svelte, None)],
        modes: &["svelte-mode", "svelte-ts-mode"],
        programs: &[&["svelteserver", "--stdio"]],
    },
    Row {
        langs: &[(Erb, None)],
        modes: &["erb-mode", "erb-ts-mode"],
        programs: &[&["herb-language-server", "--stdio"]],
    },
    Row {
        langs: &[(Elixir, None), (Heex, None)],
        modes: &["elixir-mode", "elixir-ts-mode", "heex-ts-mode"],
        programs: &[&["language_server.sh"], &["start_lexical.sh"]],
    },
    Row {
        langs: &[(Scala, None)],
        modes: &["scala-mode"],
        programs: &[&["metals"], &["metals-emacs"]],
    },
    Row {
        langs: &[(Yaml, None)],
        modes: &["yaml-ts-mode", "yaml-mode"],
        programs: &[&["yaml-language-server", "--stdio"]],
    },
    Row {
        langs: &[(Toml, None)],
        modes: &["toml-ts-mode", "conf-toml-mode"],
        programs: &[&["tombi", "lsp"]],
    },
    Row {
        langs: &[(Nix, None)],
        modes: &["nix-mode"],
        programs: &[&["nil"], &["rnix-lsp"], &["nixd"]],
    },
    Row {
        langs: &[(CSharp, None)],
        modes: &["csharp-mode", "csharp-ts-mode"],
        programs: &[
            &["omnisharp", "-lsp"],
            &["OmniSharp", "-lsp"],
            &["csharp-ls"],
        ],
    },
    Row {
        langs: &[(Lua, None)],
        modes: &["lua-mode", "lua-ts-mode"],
        programs: &[&["lua-language-server"], &["lua-lsp"]],
    },
    Row {
        langs: &[(Zig, None)],
        modes: &["zig-mode", "zig-ts-mode"],
        programs: &[&["zls"]],
    },
    Row {
        langs: &[(Swift, None)],
        modes: &["swift-mode", "swift-ts-mode"],
        programs: &[&["sourcekit-lsp"]],
    },
    Row {
        langs: &[(Css, None), (Scss, None)],
        modes: &["css-mode", "css-ts-mode", "scss-mode", "scss-ts-mode"],
        programs: &[
            &["vscode-css-language-server", "--stdio"],
            &["css-languageserver", "--stdio"],
        ],
    },
    Row {
        // Both html-ts-mode and mhtml-ts-mode visit HTML documents and use the
        // HTML language server with languageId `"html"`.
        langs: &[(Html, Some("html")), (Mhtml, Some("html"))],
        modes: &["html-mode"],
        programs: &[
            &["vscode-html-language-server", "--stdio"],
            &["html-languageserver", "--stdio"],
        ],
    },
    Row {
        langs: &[(Dockerfile, None)],
        modes: &["dockerfile-mode", "dockerfile-ts-mode"],
        programs: &[&["docker-langserver", "--stdio"]],
    },
    Row {
        // markdown-ts-mode counts as markdown-mode here
        // (`derived-mode-add-parents`).
        langs: &[(Markdown, None)],
        modes: &["markdown-mode"],
        programs: &[
            &["marksman", "server"],
            &["vscode-markdown-language-server", "--stdio"],
        ],
    },
    Row {
        langs: &[(Terraform, None)],
        modes: &["terraform-mode"],
        programs: &[&["terraform-ls", "serve"]],
    },
    Row {
        langs: &[(Xml, None)],
        modes: &["nxml-mode", "xml-mode", "xml-ts-mode"],
        programs: &[&["lemminx"]],
    },
    Row {
        langs: &[(Graphql, None)],
        modes: &["graphql-mode", "graphql-ts-mode"],
        programs: &[&["graphql-lsp", "server", "-m", "stream"]],
    },
    Row {
        langs: &[(Astro, None)],
        modes: &["astro-mode", "astro-ts-mode"],
        programs: &[&["astro-ls", "--stdio"]],
    },
    Row {
        langs: &[(Prisma, None)],
        modes: &["prisma-mode", "prisma-ts-mode"],
        programs: &[&["prisma-language-server", "--stdio"]],
    },
    Row {
        // eglot's `((latex-mode ... tex-mode) . (eglot-alternatives '("digestif" "texlab")))`.
        langs: &[(Latex, None)],
        modes: &["latex-mode", "latex-ts-mode", "tex-mode"],
        programs: &[&["digestif"], &["texlab"]],
    },
    Row {
        langs: &[(Typst, None)],
        modes: &["typst-mode", "typst-ts-mode"],
        programs: &[&["tinymist"], &["typst-lsp"]],
    },
    Row {
        // eglot's `(haskell-mode . (eglot-alternatives '(("haskell-language-server-wrapper" "--lsp") "static-ls")))`.
        langs: &[(Haskell, None)],
        modes: &["haskell-mode", "haskell-ts-mode"],
        programs: &[
            &["haskell-language-server-wrapper", "--lsp"],
            &["static-ls"],
        ],
    },
    Row {
        // eglot's `(((caml-mode :language-id "ocaml") (ocaml-ts-mode :language-id "ocaml") (tuareg-mode :language-id "ocaml") reason-mode) . ("ocamllsp"))`.
        langs: &[
            (Ocaml, Some("ocaml")),
            (OcamlInterface, Some("ocaml.interface")),
        ],
        modes: &[
            "caml-mode",
            "ocaml-ts-mode",
            "ocaml-interface-ts-mode",
            "tuareg-mode",
            "reason-mode",
        ],
        programs: &[&["ocamllsp"]],
    },
    Row {
        // eglot's `((clojure-mode clojurescript-mode clojurec-mode clojure-ts-mode) . ("clojure-lsp"))`.
        langs: &[(Clojure, None)],
        modes: &[
            "clojure-mode",
            "clojurescript-mode",
            "clojurec-mode",
            "clojure-ts-mode",
        ],
        programs: &[&["clojure-lsp"]],
    },
    Row {
        // eglot's `(erlang-mode . ("elp" "server"))`, with `erlang_ls` as fallback.
        langs: &[(Erlang, None)],
        modes: &["erlang-mode", "erlang-ts-mode"],
        programs: &[&["elp", "server"], &["erlang_ls"]],
    },
    Row {
        langs: &[(Gleam, None)],
        modes: &["gleam-mode", "gleam-ts-mode"],
        programs: &[&["gleam", "lsp"]],
    },
    Row {
        langs: &[(Fish, None)],
        modes: &["fish-mode", "fish-ts-mode"],
        programs: &[&["fish-lsp", "start"]],
    },
    Row {
        // eglot's `((nushell-mode nushell-ts-mode nu-ts-mode) . ("nu" "--lsp"))`.
        langs: &[(Nu, None)],
        modes: &["nushell-mode", "nushell-ts-mode", "nu-ts-mode"],
        programs: &[&["nu", "--lsp"]],
    },
    Row {
        // eglot's `((odin-mode odin-ts-mode) . ("ols"))`.
        langs: &[(Odin, None)],
        modes: &["odin-mode", "odin-ts-mode"],
        programs: &[&["ols"]],
    },
    Row {
        langs: &[(Glsl, None)],
        modes: &["glsl-mode", "glsl-ts-mode"],
        programs: &[&["glsl_analyzer"]],
    },
    Row {
        langs: &[(Wgsl, None)],
        modes: &["wgsl-mode", "wgsl-ts-mode"],
        programs: &[&["wgsl-analyzer"]],
    },
    Row {
        langs: &[(Cue, None)],
        modes: &["cue-mode", "cue-ts-mode"],
        programs: &[&["cue", "lsp"], &["cuelsp"]],
    },
    Row {
        langs: &[(Rego, None)],
        modes: &["rego-mode", "rego-ts-mode"],
        programs: &[&["regal", "language-server"], &["regols"]],
    },
];

/// The row that manages `lang`, if one does.
pub fn row_for(lang: Lang) -> Option<usize> {
    ROWS.iter()
        .position(|r| r.langs.iter().any(|(l, _)| *l == lang))
}

/// The language id of a buffer in `lang`: eglot's for its row, or its
/// mode's name without `-ts-mode` or `-mode`.
pub fn language_id(lang: Lang, mode_command: &str) -> String {
    if let Some(r) = row_for(lang)
        && let Some((_, Some(id))) = ROWS[r].langs.iter().find(|(l, _)| *l == lang)
    {
        return id.to_string();
    }
    mode_command
        .strip_suffix("-ts-mode")
        .or_else(|| mode_command.strip_suffix("-mode"))
        .unwrap_or(mode_command)
        .to_string()
}

/// The absolute path of `program` on `PATH` (`executable-find`), or the
/// program itself if it names a file with a directory.
pub fn executable_find(program: &str) -> Option<std::path::PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let is_exe = |p: &std::path::Path| {
        p.metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    };
    if program.contains('/') {
        let p = std::path::PathBuf::from(program);
        return is_exe(&p).then_some(p);
    }
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|d| d.join(program))
        .find(|p| is_exe(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_and_ids() {
        assert_eq!(row_for(Go), row_for(GoMod));
        assert_eq!(row_for(Go), row_for(GoWork));
        assert_eq!(row_for(TypeScript), row_for(Tsx));
        assert_eq!(row_for(Sql), None);
        assert_eq!(row_for(Elixir), row_for(Heex));
        for (lang, name) in [
            (Nix, "nix"),
            (Scala, "scala"),
            (Ruby, "ruby"),
            (Php, "php"),
            (Elixir, "elixir"),
            (Heex, "heex"),
        ] {
            assert!(ROWS[row_for(lang).unwrap()].alternatives());
            assert_eq!(language_id(lang, &format!("{name}-ts-mode")), name);
        }
        assert_eq!(language_id(Go, "go-ts-mode"), "go");
        assert_eq!(language_id(GoMod, "go-mod-ts-mode"), "go-mod");
        assert_eq!(language_id(GoWork, "go-work-ts-mode"), "go-work");
        assert_eq!(language_id(Tsx, "tsx-ts-mode"), "typescriptreact");
        assert_eq!(language_id(Terraform, "terraform-mode"), "terraform");
        assert_eq!(language_id(Zig, "zig-ts-mode"), "zig");
        assert_eq!(language_id(Kotlin, "kotlin-ts-mode"), "kotlin");
        assert!(!ROWS[row_for(Kotlin).unwrap()].alternatives());
        assert_eq!(language_id(Dart, "dart-ts-mode"), "dart");
        assert!(!ROWS[row_for(Dart).unwrap()].alternatives());
        assert_eq!(language_id(Swift, "swift-ts-mode"), "swift");
        assert!(!ROWS[row_for(Swift).unwrap()].alternatives());
        assert_eq!(language_id(Cmake, "cmake-ts-mode"), "cmake");
        assert_eq!(language_id(Lua, "lua-ts-mode"), "lua");
        assert_eq!(language_id(CSharp, "csharp-ts-mode"), "csharp");
        assert_eq!(language_id(Css, "css-ts-mode"), "css");
        assert_eq!(row_for(Css), row_for(Scss));
        assert_eq!(language_id(Scss, "scss-ts-mode"), "scss");
        assert!(ROWS[row_for(Css).unwrap()].alternatives());
        assert_eq!(language_id(Xml, "xml-ts-mode"), "xml");
        assert!(!ROWS[row_for(Xml).unwrap()].alternatives());
        assert_eq!(language_id(Graphql, "graphql-ts-mode"), "graphql");
        assert!(!ROWS[row_for(Graphql).unwrap()].alternatives());
        assert_eq!(language_id(Astro, "astro-ts-mode"), "astro");
        assert!(!ROWS[row_for(Astro).unwrap()].alternatives());
        assert_eq!(language_id(Prisma, "prisma-ts-mode"), "prisma");
        assert!(!ROWS[row_for(Prisma).unwrap()].alternatives());
        assert_eq!(language_id(Latex, "latex-ts-mode"), "latex");
        assert!(ROWS[row_for(Latex).unwrap()].alternatives());
        assert_eq!(language_id(Typst, "typst-ts-mode"), "typst");
        assert!(ROWS[row_for(Typst).unwrap()].alternatives());
        assert_eq!(language_id(Haskell, "haskell-ts-mode"), "haskell");
        assert!(ROWS[row_for(Haskell).unwrap()].alternatives());
        assert_eq!(row_for(Ocaml), row_for(OcamlInterface));
        assert_eq!(language_id(Ocaml, "ocaml-ts-mode"), "ocaml");
        assert_eq!(
            language_id(OcamlInterface, "ocaml-interface-ts-mode"),
            "ocaml.interface"
        );
        assert!(!ROWS[row_for(Ocaml).unwrap()].alternatives());
        assert_eq!(language_id(Clojure, "clojure-ts-mode"), "clojure");
        assert!(!ROWS[row_for(Clojure).unwrap()].alternatives());
        assert_eq!(language_id(Erlang, "erlang-ts-mode"), "erlang");
        assert!(ROWS[row_for(Erlang).unwrap()].alternatives());
        assert_eq!(language_id(Gleam, "gleam-ts-mode"), "gleam");
        assert!(!ROWS[row_for(Gleam).unwrap()].alternatives());
        assert_eq!(language_id(Fish, "fish-ts-mode"), "fish");
        assert!(!ROWS[row_for(Fish).unwrap()].alternatives());
        assert_eq!(language_id(Nu, "nu-ts-mode"), "nu");
        assert!(!ROWS[row_for(Nu).unwrap()].alternatives());
        assert_eq!(language_id(Odin, "odin-ts-mode"), "odin");
        assert!(!ROWS[row_for(Odin).unwrap()].alternatives());
        assert_eq!(language_id(Glsl, "glsl-ts-mode"), "glsl");
        assert!(!ROWS[row_for(Glsl).unwrap()].alternatives());
        assert_eq!(language_id(Wgsl, "wgsl-ts-mode"), "wgsl");
        assert!(!ROWS[row_for(Wgsl).unwrap()].alternatives());
        assert_eq!(language_id(Cue, "cue-ts-mode"), "cue");
        assert!(ROWS[row_for(Cue).unwrap()].alternatives());
        assert_eq!(language_id(Rego, "rego-ts-mode"), "rego");
        assert!(ROWS[row_for(Rego).unwrap()].alternatives());
        assert_eq!(row_for(Html), row_for(Mhtml));
        assert_eq!(language_id(Html, "html-ts-mode"), "html");
        assert_eq!(language_id(Mhtml, "mhtml-ts-mode"), "html");
        assert!(ROWS[row_for(Html).unwrap()].alternatives());
        assert!(ROWS[row_for(Lua).unwrap()].alternatives());
        // eglot has no id of its own for C++, so it is the mode's name.
        assert_eq!(row_for(C), row_for(Cpp));
        assert_eq!(language_id(Cpp, "c++-ts-mode"), "c++");
        assert!(ROWS[row_for(Cmake).unwrap()].alternatives());
        assert!(ROWS[row_for(C).unwrap()].alternatives());
        assert!(!ROWS[row_for(Go).unwrap()].alternatives());
    }
}
