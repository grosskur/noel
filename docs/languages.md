# Languages

These modes use tree-sitter grammars built into noel. **Name** is what
`[language.NAME]` and `[keys.NAME]` take in the
[config](configuration.md#languages). noel picks a mode from the file's name,
its `#!` line or an Emacs mode line such as `-*- mode: c++ -*-`.

The design describes each language's
[grammar and indentation](design.md#151-languages).

## Systems and application

| Language | Name | Files |
|---|---|---|
| C | `c` | `*.c`, `*.h` |
| C++ | `cpp` | `*.cc`, `*.hh`, `*.cpp`, `*.hpp`, `*.cxx`, `*.hxx`, `*.c++`, `*.h++`, `*.C`, `*.CC`, `*.H`, `*.HH`, `*.ii` |
| C# | `csharp` | `*.cs` |
| Clojure | `clojure` | `*.clj`, `*.cljs`, `*.cljc`, `*.edn`, `*.bb` |
| Dart | `dart` | `*.dart` |
| Elixir | `elixir` | `*.ex`, `*.exs`, `*.elixir`, `mix.lock` |
| Erlang | `erlang` | `*.erl`, `*.hrl`, `*.escript` |
| Gleam | `gleam` | `*.gleam` |
| GLSL | `glsl` | `*.glsl`, `*.vert`, `*.frag`, `*.geom`, `*.tesc`, `*.tese`, `*.comp`, `*.rgen`, `*.rmiss`, `*.rchit`, `*.rahit`, `*.rint`, `*.rcall`, `*.mesh`, `*.task` |
| Go | `go` | `*.go` |
| Go modules | `gomod` | `go.mod` |
| Go workspaces | `gowork` | `go.work` |
| Haskell | `haskell` | `*.hs`, `*.hs-boot`, `*.hsig`, `*.hsc` |
| Java | `java` | `*.java` |
| JavaScript | `javascript` | `*.js`, `*.mjs`, `*.cjs`, `*.jsx` |
| Kotlin | `kotlin` | `*.kt`, `*.kts` |
| Lua | `lua` | `*.lua` |
| OCaml | `ocaml` | `*.ml` |
| OCaml interfaces | `ocaml-interface` | `*.mli` |
| Odin | `odin` | `*.odin` |
| Python | `python` | `*.py`, `*.pyi`, `*.pyw` |
| Ruby | `ruby` | `*.rb`, `*.rbw`, `*.ru`, `*.rake`, `*.thor`, `*.axlsx`, `*.jbuilder`, `*.rabl`, `*.gemspec`, `*.podspec`, `Gemfile`, `Rakefile`, `Capfile`, `Thorfile`, `Puppetfile`, `Berksfile`, `Brewfile`, `Fastfile`, `Vagrantfile`, `Guardfile`, `Podfile` |
| Rust | `rust` | `*.rs` |
| Scala | `scala` | `*.scala`, `*.sc`, `*.sbt` |
| Swift | `swift` | `*.swift`, `*.swiftinterface` |
| TypeScript | `typescript` | `*.ts`, `*.mts`, `*.cts` |
| TSX | `tsx` | `*.tsx` |
| WGSL and WESL | `wgsl` | `*.wgsl`, `*.wesl` |
| Zig | `zig` | `*.zig`, `*.zon` |

A `*.h` file opens as C++ when its contents read as C++.

## Web

| Language | Name | Files |
|---|---|---|
| Astro | `astro` | `*.astro` |
| CSS | `css` | `*.css` |
| ERB | `erb` | `*.erb` |
| HEEx | `heex` | `*.heex`, `*.eex`, `*.leex` |
| HTML | `mhtml` | `*.html`, `*.htm`, `*.shtml`, `*.shtm`, `*.xhtml`, `*.xhtm` |
| HTML alone | `html` | None; choose it with a mode line |
| PHP | `php` | `*.php`, `*.phps`, `*.php3`, `*.php4`, `*.php5`, `*.phtml`, `*.inc`, `*.stub`, `.php_cs`, `.php_cs.dist` |
| SCSS | `scss` | `*.scss` |
| Svelte | `svelte` | `*.svelte` |
| Vue | `vue` | `*.vue` |

## Data and documents

| Language | Name | Files |
|---|---|---|
| CUE | `cue` | `*.cue` |
| Diffs | `diff` | `*.diff`, `*.patch` |
| GraphQL | `graphql` | `*.graphql`, `*.gql`, `*.graphqls` |
| JSON | `json` | `*.json`, `*.jsonc`, `*.jsonl`, `*.ndjson` |
| LaTeX | `latex` | `*.tex`, `*.TeX`, `*.ltx`, `*.sty`, `*.cls`, `*.clo`, `*.dtx`, `*.ins` |
| Markdown | `markdown` | `*.md`, `*.markdown`, `*.mdx` |
| Prisma | `prisma` | `*.prisma` |
| Protobuf | `proto` | `*.proto` |
| Protobuf text format | `textproto` | `*.textproto`, `*.txtpb`, `*.textpb`, `*.pbtxt` |
| Rego | `rego` | `*.rego` |
| SQL | `sql` | `*.sql` |
| TOML | `toml` | `*.toml`, `Cargo.lock` |
| Typst | `typst` | `*.typ` |
| XML | `xml` | `*.xml`, `*.svg`, `*.xsl`, `*.xslt`, `*.xsd`, `*.plist`, `*.csproj`, `*.fsproj`, `*.vbproj`, `*.props`, `*.targets`, `*.dbk`, `*.docbook`, `*.slnx`, `*.rss`, `*.atom`, `*.wsdl`, `*.rng`, `*.xaml`, `*.pom` |
| YAML | `yaml` | `*.yml`, `*.yaml` |

## Build and infrastructure

| Language | Name | Files |
|---|---|---|
| Bash and other shells | `bash` | `*.sh`, `*.bash`, `.bashrc`, `.bash_profile`, `.profile`, `.zshrc` |
| Bazel and Starlark | `starlark` | `BUILD`, `BUILD.bazel`, `WORKSPACE`, `WORKSPACE.bazel`, `MODULE.bazel`, `*.bzl`, `*.bazel`, `*.BUILD`, `*.star`, `BUCK` |
| CMake | `cmake` | `CMakeLists.txt`, `*.cmake` |
| Dockerfiles | `dockerfile` | `Dockerfile`, `Dockerfile.*`, `*.dockerfile`, `*.Dockerfile`, `Containerfile`, `Containerfile.*` |
| Fish | `fish` | `*.fish` |
| HCL | `hcl` | `*.hcl`, `*.nomad` |
| Justfiles | `just` | `justfile`, `Justfile`, `.justfile`, `*.just` |
| Makefiles | `make` | `Makefile`, `makefile`, `GNUmakefile`, `*.mk`, `*.make` |
| Nix | `nix` | `*.nix` |
| Nushell | `nu` | `*.nu` |
| Terraform | `terraform` | `*.tf`, `*.tfvars` |
| Tree-sitter queries | `query` | `queries/*.scm` |

## Embedded languages

- **HTML** files highlight JavaScript, JSDoc and CSS. The `html` mode treats
  a file as HTML alone.
- **PHP** includes PHPDoc and the surrounding HTML.
- **Astro, Vue and Svelte** components include JavaScript, TypeScript, CSS
  and SCSS.
- **HEEx** includes Elixir expressions, and Elixir highlights `~H` templates.
- **ERB** includes Ruby.
- **SQL** is highlighted inside strings in Go, Rust, JavaScript, TypeScript,
  TSX, Python, Ruby, PHP and Elixir. noel recognizes common statements. You
  can also mark a string with a `sql` tag or a `/* sql */` comment before it.

CSS and SCSS show inline color swatches, and `css-cycle-color-format`
switches a color between formats.
