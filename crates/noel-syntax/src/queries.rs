//! Highlight queries (design §15.2).
//!
//! `just sync-queries` vendors each language's queries from its grammar
//! crate into `runtime/queries/<name>/highlights.scm`, and they are
//! embedded here. A file at `<dir>/<name>/highlights.scm` in the override
//! directory (`~/.config/noel/queries`) replaces the embedded query.
//! Queries compile on first use; [`reload_queries`] compiles them again
//! for `M-x noel-reload-queries`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tree_sitter::{Query, QueryError, QueryErrorKind};

use crate::highlight::face_for_capture;
use crate::language::{LANGUAGES, Lang};

/// A compiled highlight query, with the face of each capture.
pub struct HighlightQuery {
    pub query: Query,
    /// Whether every pattern fits within a single top-level item.
    pub(crate) per_item: bool,
    /// The face of each capture, by capture index.
    pub(crate) faces: Box<[Option<&'static str>]>,
    /// Captures named `@_name`, which only feed predicates: highlighting
    /// skips them.
    pub(crate) hidden: Box<[bool]>,
    /// For a query of ranked captures ([`crate::ranked`]), each capture's
    /// rule, `None` for hidden ones.
    pub(crate) ranks: Option<Box<[Option<crate::ranked::Rule>]>>,
}

impl HighlightQuery {
    /// Compiles `source` for `lang`. `path` names the source in messages.
    /// Predicates other than the text predicates tree-sitter evaluates
    /// (`#eq?`, `#match?`, `#any-of?` and their negations) are ignored and
    /// reported in the second result.
    pub fn new(
        lang: Lang,
        source: &str,
        path: &Path,
    ) -> Result<(HighlightQuery, Vec<String>), String> {
        HighlightQuery::for_language(&lang.grammar(), source, path)
    }

    /// [`HighlightQuery::new`] for a grammar that isn't a [`Lang`]'s, such
    /// as Markdown's inline one.
    pub fn for_language(
        language: &tree_sitter::Language,
        source: &str,
        path: &Path,
    ) -> Result<(HighlightQuery, Vec<String>), String> {
        let query = Query::new(language, source).map_err(|e| query_error(path, source, &e))?;
        let mut warnings = Vec::new();
        for i in 0..query.pattern_count() {
            let ops = query
                .general_predicates(i)
                .iter()
                .map(|p| p.operator.to_string())
                .chain(query.property_predicates(i).iter().map(|(p, positive)| {
                    format!("{} {}", if *positive { "is?" } else { "is-not?" }, p.key)
                }))
                .chain(
                    query
                        .property_settings(i)
                        .iter()
                        .map(|_| "set!".to_string()),
                );
            for op in ops {
                let (row, col) = row_col(source, query.start_byte_for_pattern(i));
                warnings.push(format!(
                    "{}:{row}:{col}: unsupported predicate #{op} (ignored)",
                    path.display()
                ));
            }
        }
        let names = query.capture_names();
        let faces = names.iter().map(|n| face_for_capture(n)).collect();
        let hidden: Box<[bool]> = names.iter().map(|n| n.starts_with('_')).collect();
        let rules: Box<[Option<crate::ranked::Rule>]> =
            names.iter().map(|n| crate::ranked::parse_rule(n)).collect();
        let ranked = rules.iter().any(Option::is_some)
            && rules.iter().zip(&hidden).all(|(r, h)| r.is_some() || *h);
        Ok((
            HighlightQuery {
                query,
                per_item: false,
                faces,
                hidden,
                ranks: ranked.then_some(rules),
            },
            warnings,
        ))
    }
}

fn row_col(source: &str, offset: usize) -> (usize, usize) {
    let before = &source[..offset.min(source.len())];
    let row = before.matches('\n').count() + 1;
    let col = before.len() - before.rfind('\n').map_or(0, |i| i + 1) + 1;
    (row, col)
}

fn query_error(path: &Path, source: &str, e: &QueryError) -> String {
    let what = match e.kind {
        QueryErrorKind::Syntax => "invalid syntax",
        QueryErrorKind::NodeType => "invalid node type",
        QueryErrorKind::Field => "invalid field name",
        QueryErrorKind::Capture => "invalid capture name",
        QueryErrorKind::Predicate => "invalid predicate",
        QueryErrorKind::Structure => "impossible pattern",
        QueryErrorKind::Language => "incompatible language",
    };
    let (row, col) = row_col(source, e.offset);
    let message = e.message.lines().next().unwrap_or("").trim();
    if message.is_empty() {
        format!("{}:{row}:{col}: {what}", path.display())
    } else {
        format!("{}:{row}:{col}: {what}: {message}", path.display())
    }
}

/// The embedded highlight query for `lang`.
pub fn embedded_query(lang: Lang) -> &'static str {
    macro_rules! q {
        ($name:literal) => {
            include_str!(concat!(
                "../../../runtime/queries/",
                $name,
                "/highlights.scm"
            ))
        };
    }
    match lang {
        Lang::Go => q!("go"),
        // noel's own queries for the ECMAScript languages share a base.
        Lang::TypeScript => concat!(q!("ecma"), q!("typescript")),
        Lang::Tsx => concat!(q!("ecma"), q!("typescript"), q!("tsx")),
        Lang::Rust => q!("rust"),
        Lang::Yaml => q!("yaml"),
        Lang::Json => q!("json"),
        Lang::Sql => q!("sql"),
        Lang::Proto => q!("proto"),
        // Terraform and HCL share noel's own query.
        Lang::Terraform | Lang::Hcl => q!("hcl"),
        Lang::Starlark => q!("starlark"),
        Lang::Bash => q!("bash"),
        Lang::Make => q!("make"),
        Lang::Python => q!("python"),
        Lang::Markdown => q!("markdown"),
        Lang::Toml => q!("toml"),
        Lang::C => q!("c"),
        Lang::Cpp => q!("cpp"),
        Lang::Java => q!("java"),
        Lang::JavaScript => concat!(q!("ecma"), q!("javascript")),
        Lang::Diff => q!("diff"),
        Lang::Dockerfile => q!("dockerfile"),
        Lang::GoMod => q!("gomod"),
        Lang::GoWork => q!("gowork"),
        Lang::Just => q!("just"),
        Lang::TextProto => q!("textproto"),
        Lang::Query => q!("query"),
        Lang::Zig => q!("zig"),
        Lang::Cmake => q!("cmake"),
        Lang::Lua => q!("lua"),
        Lang::CSharp => q!("csharp"),
        Lang::Css => q!("css"),
        Lang::Html | Lang::Mhtml => q!("html"),
        Lang::Kotlin => q!("kotlin"),
        Lang::Swift => q!("swift"),
        Lang::Ruby => q!("ruby"),
        Lang::Php => q!("php"),
        Lang::Elixir => q!("elixir"),
        Lang::Erb => q!("erb"),
        Lang::Vue => q!("vue"),
        Lang::Svelte => q!("svelte"),
        Lang::Heex => q!("heex"),
        Lang::Nix => q!("nix"),
        Lang::Dart => q!("dart"),
        Lang::Scala => q!("scala"),
        Lang::Xml => q!("xml"),
        Lang::Graphql => q!("graphql"),
        Lang::Scss => q!("scss"),
        Lang::Astro => q!("astro"),
        Lang::Prisma => q!("prisma"),
        Lang::Latex => q!("latex"),
        Lang::Typst => q!("typst"),
        Lang::Haskell => q!("haskell"),
        Lang::Ocaml | Lang::OcamlInterface => q!("ocaml"),
        Lang::Clojure => q!("clojure"),
        Lang::Erlang => q!("erlang"),
        Lang::Gleam => q!("gleam"),
        Lang::Fish => q!("fish"),
        Lang::Nu => q!("nu"),
        Lang::Odin => q!("odin"),
        Lang::Glsl => q!("glsl"),
        Lang::Wgsl => q!("wgsl"),
        Lang::Cue => q!("cue"),
        Lang::Rego => q!("rego"),
    }
}

fn embedded_path(lang: Lang) -> PathBuf {
    let name = match lang {
        Lang::Terraform => "hcl",
        Lang::Mhtml => "html",
        Lang::OcamlInterface => "ocaml",
        _ => lang.info().name,
    };
    Path::new("runtime/queries")
        .join(name)
        .join("highlights.scm")
}

struct Registry {
    dir: Option<PathBuf>,
    compiled: BTreeMap<Lang, Arc<HighlightQuery>>,
    /// The queries that aren't a language's own, once compiled.
    extra: BTreeMap<Extra, Arc<HighlightQuery>>,
    /// Problems found while compiling on first use, not yet taken.
    errors: Vec<String>,
}

static REGISTRY: Mutex<Registry> = Mutex::new(Registry {
    dir: None,
    compiled: BTreeMap::new(),
    extra: BTreeMap::new(),
    errors: Vec::new(),
});

fn registry() -> MutexGuard<'static, Registry> {
    REGISTRY.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Sets the override directory, or clears it, and drops the compiled
/// queries so each compiles again on next use.
pub fn set_query_dir(dir: Option<PathBuf>) {
    let mut r = registry();
    r.dir = dir;
    r.compiled.clear();
    r.extra.clear();
}

/// The highlight query for `lang`, compiled on first use. An override
/// that doesn't compile falls back to the embedded query; the error is
/// kept for [`take_query_errors`].
pub fn highlight_query(lang: Lang) -> Arc<HighlightQuery> {
    let mut r = registry();
    if let Some(q) = r.compiled.get(&lang) {
        return q.clone();
    }
    let (q, mut errors) = compile(lang, r.dir.as_deref());
    let q = Arc::new(q);
    r.compiled.insert(lang, q.clone());
    r.errors.append(&mut errors);
    q
}

/// A query that isn't a language's own: for the text one language has
/// inside another's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Extra {
    /// Markdown's inline content.
    MarkdownInline,
    /// JavaScript's doc comments, which js-ts-mode parses with the jsdoc
    /// grammar.
    Jsdoc,
    /// `mhtml-ts-mode`'s `<style>`: CSS's own query, and `color_value`
    /// in `font-lock-variable-name-face`, as
    /// `mhtml-ts-mode--colorize-css-value` shows it.
    MhtmlCss,
    /// `mhtml-ts-mode`'s `<script>`.
    MhtmlJs,
    /// The doc comments of `mhtml-ts-mode`'s `<script>`.
    MhtmlJsdoc,
    Phpdoc,
    /// PHP fences that omit the opening tag use a different grammar.
    PhpOnly,
}

pub(crate) fn php_only_query() -> Arc<HighlightQuery> {
    Extra::PhpOnly.query()
}

pub(crate) fn phpdoc_query() -> Arc<HighlightQuery> {
    Extra::Phpdoc.query()
}

impl Extra {
    const ALL: [Extra; 7] = [
        Extra::MarkdownInline,
        Extra::Jsdoc,
        Extra::MhtmlCss,
        Extra::MhtmlJs,
        Extra::MhtmlJsdoc,
        Extra::Phpdoc,
        Extra::PhpOnly,
    ];

    /// The query's grammar, its directory under `runtime/queries` (an
    /// override's too) and its embedded text.
    fn source(self) -> (tree_sitter::Language, &'static str, &'static str) {
        match self {
            Extra::MarkdownInline => (
                crate::markdown::inline_language(),
                "markdown_inline",
                include_str!("../../../runtime/queries/markdown_inline/highlights.scm"),
            ),
            Extra::Jsdoc => (
                tree_sitter_jsdoc::LANGUAGE.into(),
                "jsdoc",
                include_str!("../../../runtime/queries/jsdoc/highlights.scm"),
            ),
            Extra::MhtmlCss => (
                tree_sitter_css::LANGUAGE.into(),
                "mhtml_css",
                concat!(
                    include_str!("../../../runtime/queries/css/highlights.scm"),
                    "\n(color_value) @r4.font-lock-variable-name-face\n"
                ),
            ),
            Extra::MhtmlJs => (
                tree_sitter_javascript::LANGUAGE.into(),
                "mhtml_js",
                include_str!("../../../runtime/queries/mhtml_js/highlights.scm"),
            ),
            Extra::PhpOnly => (
                tree_sitter_php::LANGUAGE_PHP_ONLY.into(),
                "php",
                embedded_query(Lang::Php),
            ),
            Extra::Phpdoc => (
                tree_sitter_phpdoc::LANGUAGE.into(),
                "phpdoc",
                include_str!("../../../runtime/queries/phpdoc/highlights.scm"),
            ),
            Extra::MhtmlJsdoc => (
                tree_sitter_jsdoc::LANGUAGE.into(),
                "mhtml_jsdoc",
                include_str!("../../../runtime/queries/mhtml_jsdoc/highlights.scm"),
            ),
        }
    }

    fn compile(self, dir: Option<&Path>) -> (HighlightQuery, Vec<String>) {
        let (language, name, source) = self.source();
        // The embedded CSS query is CSS's file with a line more.
        let file = if self == Extra::MhtmlCss { "css" } else { name };
        let path = Path::new("runtime/queries")
            .join(file)
            .join("highlights.scm");
        compile_from(&language, name, source, &path, dir)
    }

    /// The query, compiled on first use as [`highlight_query`]'s are.
    fn query(self) -> Arc<HighlightQuery> {
        let mut r = registry();
        if let Some(q) = r.extra.get(&self) {
            return q.clone();
        }
        let (q, mut errors) = self.compile(r.dir.as_deref());
        let q = Arc::new(q);
        r.extra.insert(self, q.clone());
        r.errors.append(&mut errors);
        q
    }
}

/// The highlight query for the inline content of Markdown, in
/// `markdown_inline/highlights.scm`.
pub fn markdown_inline_query() -> Arc<HighlightQuery> {
    Extra::MarkdownInline.query()
}

/// The highlight query for the doc comments of JavaScript, in
/// `jsdoc/highlights.scm`.
pub fn jsdoc_query() -> Arc<HighlightQuery> {
    Extra::Jsdoc.query()
}

/// The highlight query for a `<style>` in `mhtml-ts-mode`.
pub fn mhtml_css_query() -> Arc<HighlightQuery> {
    Extra::MhtmlCss.query()
}

/// The highlight query for a `<script>` in `mhtml-ts-mode`, in
/// `mhtml_js/highlights.scm`.
pub fn mhtml_js_query() -> Arc<HighlightQuery> {
    Extra::MhtmlJs.query()
}

/// The highlight query for the doc comments of a `<script>` in
/// `mhtml-ts-mode`, in `mhtml_jsdoc/highlights.scm`.
pub fn mhtml_jsdoc_query() -> Arc<HighlightQuery> {
    Extra::MhtmlJsdoc.query()
}

/// Problems found while compiling queries on first use since the last
/// call, as `path:line:column: message` strings.
pub fn take_query_errors() -> Vec<String> {
    std::mem::take(&mut registry().errors)
}

use std::sync::atomic::{AtomicU64, Ordering};

static QUERY_GEN: AtomicU64 = AtomicU64::new(0);

/// Monotonic generation incremented each time [`reload_queries`] runs.
pub fn query_generation() -> u64 {
    QUERY_GEN.load(Ordering::Relaxed)
}

/// Compiles every language's query again, reading the override directory
/// afresh (`M-x noel-reload-queries`). Returns the problems found.
pub fn reload_queries() -> Vec<String> {
    let dir = registry().dir.clone();
    let mut compiled = BTreeMap::new();
    let mut errors = Vec::new();
    for l in LANGUAGES {
        let (q, mut e) = compile(l.lang, dir.as_deref());
        compiled.insert(l.lang, Arc::new(q));
        errors.append(&mut e);
    }
    let mut extra = BTreeMap::new();
    for x in Extra::ALL {
        let (q, mut e) = x.compile(dir.as_deref());
        extra.insert(x, Arc::new(q));
        errors.append(&mut e);
    }
    let mut r = registry();
    r.compiled = compiled;
    r.extra = extra;
    r.errors.clear();
    QUERY_GEN.fetch_add(1, Ordering::Relaxed);
    errors
}

fn compile(lang: Lang, dir: Option<&Path>) -> (HighlightQuery, Vec<String>) {
    compile_from(
        &lang.grammar(),
        lang.info().name,
        embedded_query(lang),
        &embedded_path(lang),
        dir,
    )
}

/// Validate the overrides for a language without changing the shared
/// registry. Include queries for embedded syntax such as Markdown inline
/// text. A broken override is reported and left out of the active paths.
pub fn check_overrides(lang: Lang, dir: &Path) -> (Vec<PathBuf>, Vec<String>) {
    let mut paths = Vec::new();
    let mut warnings = Vec::new();
    let mut check = |grammar: tree_sitter::Language, name: &str| {
        if let Some((path, _)) = load_override(&grammar, dir, name, &mut warnings) {
            paths.push(path);
        }
    };
    check(lang.grammar(), lang.info().name);
    for extra in Extra::ALL {
        let parent = match extra {
            Extra::MarkdownInline | Extra::PhpOnly => Lang::Markdown,
            Extra::Jsdoc => Lang::JavaScript,
            Extra::MhtmlCss | Extra::MhtmlJs | Extra::MhtmlJsdoc => Lang::Mhtml,
            Extra::Phpdoc => Lang::Php,
        };
        if parent == lang {
            let (grammar, name, _) = extra.source();
            check(grammar, name);
        }
    }
    (paths, warnings)
}

fn load_override(
    language: &tree_sitter::Language,
    dir: &Path,
    name: &str,
    errors: &mut Vec<String>,
) -> Option<(PathBuf, HighlightQuery)> {
    let path = dir.join(name).join("highlights.scm");
    match std::fs::read_to_string(&path) {
        Ok(source) => match HighlightQuery::for_language(language, &source, &path) {
            Ok((q, mut warnings)) => {
                errors.append(&mut warnings);
                return Some((path, q));
            }
            Err(e) => errors.push(e),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => errors.push(format!("{}: {e}", path.display())),
    }
    None
}

/// The query in `dir/NAME/highlights.scm`, or else `embedded`, whose
/// path is `path`, for `language`.
fn compile_from(
    language: &tree_sitter::Language,
    name: &str,
    embedded: &str,
    path: &Path,
    dir: Option<&Path>,
) -> (HighlightQuery, Vec<String>) {
    let mut errors = Vec::new();
    if let Some(dir) = dir
        && let Some((_, q)) = load_override(language, dir, name, &mut errors)
    {
        return (q, errors);
    }
    match HighlightQuery::for_language(language, embedded, path) {
        Ok((mut q, mut warnings)) => {
            q.per_item = matches!(
                name,
                "go" | "rust" | "javascript" | "typescript" | "tsx" | "c" | "cpp"
            );
            errors.append(&mut warnings);
            (q, errors)
        }
        Err(e) => {
            // The embedded queries are tested to compile, so this is a
            // bug; highlight nothing rather than fail.
            errors.push(e);
            let (q, _) =
                HighlightQuery::for_language(language, "", path).expect("an empty query compiles");
            (q, errors)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_embedded_query_compiles_without_unsupported_predicates() {
        for l in LANGUAGES {
            let path = embedded_path(l.lang);
            match HighlightQuery::new(l.lang, embedded_query(l.lang), &path) {
                Ok((_, warnings)) => assert!(warnings.is_empty(), "{warnings:#?}"),
                Err(e) => panic!("{e}"),
            }
        }
        for x in Extra::ALL {
            let (_, warnings) = x.compile(None);
            assert!(warnings.is_empty(), "{x:?}: {warnings:#?}");
        }
    }

    #[test]
    fn errors_name_the_file_and_position() {
        let e = HighlightQuery::new(Lang::Go, "(identifier) @x\n  (nope) @y", Path::new("q.scm"))
            .err()
            .unwrap();
        assert_eq!(e, "q.scm:2:4: invalid node type: \"nope\"");
        let e = HighlightQuery::new(Lang::Go, "(identifier", Path::new("q.scm"))
            .err()
            .unwrap();
        assert!(e.starts_with("q.scm:1:"), "{e}");
        let (_, w) = HighlightQuery::new(
            Lang::Go,
            "(comment) @c\n((identifier) @x (#is-not? local))",
            Path::new("q.scm"),
        )
        .unwrap();
        assert_eq!(
            w,
            ["q.scm:2:1: unsupported predicate #is-not? local (ignored)"]
        );
    }

    #[test]
    fn overrides_replace_the_embedded_query_and_reload() {
        // Other tests share the registry, so this one overrides only diff,
        // which they don't use.
        let dir = std::env::temp_dir().join(format!("noel-queries-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("diff")).unwrap();
        std::fs::write(dir.join("diff/highlights.scm"), "(addition) @string\n").unwrap();
        set_query_dir(Some(dir.clone()));
        assert_eq!(highlight_query(Lang::Diff).query.pattern_count(), 1);
        assert!(highlight_query(Lang::Rust).query.pattern_count() > 1);

        std::fs::write(dir.join("diff/highlights.scm"), "(nope) @x\n").unwrap();
        let errors = reload_queries();
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].ends_with("diff/highlights.scm:1:2: invalid node type: \"nope\""));
        // The embedded query is used instead.
        assert!(highlight_query(Lang::Diff).query.pattern_count() > 1);

        set_query_dir(None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
