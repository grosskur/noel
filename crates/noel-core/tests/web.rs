//! Editing CSS, HTML, and MHTML where the oracle Emacs can't show what noel
//! does (design §15.1). What `css-ts-mode`, `html-ts-mode`, and `mhtml-ts-mode`
//! do is in the batch oracle (`*css*`, `*html*`, `*mhtml*`), the terminal
//! oracle (`modeline-{css,html,mhtml}*`), the highlight/imenu/structure/
//! positions recordings, and `noel-syntax`'s indent tests. These are the rest:
//!
//! - Which mode a file opens in, by its name, its first characters or a
//!   cookie: both oracle harnesses turn Emacs's choosing off, and a case
//!   names its mode. What is expected here is what the oracle Emacs chose
//!   for the same files when asked by hand (`find-file-noselect` after
//!   `tests/author.el`).
//! - CSS color swatches on the screen grid: the colors themselves, which
//!   the terminal oracle's 256-color terminal has only the nearest palette
//!   entries of, and turning them off with `css-fontify-colors` and
//!   `mhtml-ts-mode-css-fontify-colors`.
//! - `css-cycle-color-format` on `rgb()` / `rgba()` -> named color or hex:
//!   in GNU Emacs's `css-ts-mode`, `css--rgb-to-named-color-or-hex` runs two
//!   `(kill-sexp)` calls; deleting `rgb` turns the remaining `(r, g, b)` into
//!   a syntax error so the second `(kill-sexp)` corrupts the buffer to
//!   `blue, 0, 255);`. noel replaces the whole `rgb(...)`/`rgba(...)` cleanly,
//!   matching Emacs's `css-mode`.
//! - Dynamic mode-line name in `mhtml-ts-mode` inside a `/** JSDoc */` comment
//!   (which shows `HTML+`, since `treesit-language-at` returns `jsdoc`).
//! - Broken-code indentation recovery while typing unclosed `{` in CSS and
//!   embedded JS.
//! - The `indent-offset` of `[language.css]` and `[language.javascript]`
//!   in a `<style>` and a `<script>`: a case's `--- set` lines are global
//!   settings, and these are a language's.
//! - Filling in a `<style>` or a `<script>`, where noel fills as the
//!   block's language does and Emacs as HTML text.
//! - `indent-region` over an embedded block of more than the 400 lines
//!   treesit's `indent-region` works out at a time: past the first 400
//!   Emacs indents a `<script>`'s lines from where they were, not from
//!   their tag.

use noel_core::ColorDepth;
use noel_core::color::approximate;
use noel_core::settings::{SettingId, Value};
use noel_core::testing::Harness;

#[test]
fn detects_css_html_and_mhtml_files() {
    let mut h = Harness::new().file("style.css", "body { margin: 0; }\n");
    h.run();
    assert!(h.screen().contains("(CSS)"), "{}", h.screen());

    for name in [
        "index.html",
        "page.htm",
        "doc.xhtml",
        "inc.shtml",
        "page.html.en",
    ] {
        let mut h = Harness::new().file(name, "<p>hi</p>\n");
        h.run();
        assert!(h.screen().contains("(HTML+)"), "{name}: {}", h.screen());
    }

    // A file that no name pattern claims is HTML if it begins like HTML
    // (Emacs's `magic-fallback-mode-alist`), and one that a mode noel
    // doesn't have claims is not: it is text, noel's mode for the rest.
    for (name, text, mode) in [
        ("page", "<!DOCTYPE html>\n<html></html>\n", "(HTML+)"),
        ("README", "<html></html>\n", "(HTML+)"),
        ("page.bak", "<!-- old -->\n<html></html>\n", "(HTML+)"),
        ("page", "<p>hi</p>\n<html></html>\n", "(Text)"),
        ("mail.txt", "<!DOCTYPE html>\n<html></html>\n", "(Text)"),
        ("notes.org", "<!DOCTYPE html>\n<html></html>\n", "(Text)"),
        ("doc.xml", "<!DOCTYPE html>\n<html></html>\n", "(XML)"),
    ] {
        let mut h = Harness::new().file(name, text);
        h.run();
        assert!(h.screen().contains(mode), "{name}: {}", h.screen());
    }

    // Local-variable cookies select html-ts-mode, css-ts-mode, or mhtml-ts-mode.
    let mut h = Harness::new().file("notes", "<!-- -*- mode: html -*- -->\n<p>hi</p>\n");
    h.run();
    assert!(h.screen().contains("(HTML)"), "{}", h.screen());

    let mut h = Harness::new().file("notes", "/* -*- mode: css -*- */\n.a {}\n");
    h.run();
    assert!(h.screen().contains("(CSS)"), "{}", h.screen());

    let mut h = Harness::new().file("notes", "<!-- -*- mode: mhtml -*- -->\n<p>hi</p>\n");
    h.run();
    assert!(h.screen().contains("(HTML+)"), "{}", h.screen());
}

#[test]
fn css_fontifies_color_swatches_and_respects_setting() {
    let src =
        ".a {\n  a: red;\n  b: #00ff00;\n  c: rgb(0, 0, 255);\n  d: hsl(120, 100%, 25%);\n}\n";
    let mut h = Harness::new().file("style.css", src);
    h.run();
    let grid = h.ed.last_grid.as_ref().expect("grid");
    // Each color's text, from column 5 of its row, is on that color, in
    // black or white, whichever shows on it: the nearest to them that
    // the test's terminal of 256 colors has. The last is hsl's as Emacs
    // computes it: #007f00, not the #008000 of rounding.
    let shown = |r, g, b| Some(approximate((r, g, b), ColorDepth::TwoFiftySix));
    let black = shown(0, 0, 0);
    let white = shown(255, 255, 255);
    for (row, text, bg, fg) in [
        (1, "red", shown(255, 0, 0), white),
        (2, "#00ff00", shown(0, 255, 0), black),
        (3, "rgb(0, 0, 255)", shown(0, 0, 255), white),
        (4, "hsl(120, 100%, 25%)", shown(0, 127, 0), white),
    ] {
        for (i, c) in text.chars().enumerate() {
            let cell = grid.cell(5 + i as u16, row);
            assert_eq!(cell.text.as_str(), c.to_string(), "row {row}");
            assert_eq!(cell.style.bg, bg, "row {row}, column {i}");
            assert_eq!(cell.style.fg, fg, "row {row}, column {i}");
        }
        // And nothing around it.
        assert_eq!(grid.cell(4, row).style.bg, None, "row {row}");
        let after = grid.cell(5 + text.len() as u16, row);
        assert_eq!(after.style.bg, None, "row {row}");
    }

    // Turning `css-fontify-colors` off removes all swatch backgrounds.
    let mut h = Harness::new()
        .set("css-fontify-colors", "nil")
        .file("style.css", src);
    h.run();
    let grid = h.ed.last_grid.as_ref().expect("grid");
    for row in 1..=4 {
        assert_eq!(
            grid.cell(5, row).style.bg,
            None,
            "row {row} should have no bg when css-fontify-colors is nil"
        );
    }
}

#[test]
fn mhtml_css_swatches_respect_mhtml_setting() {
    let src = "<html>\n<style>\n  .a { color: #ff0000; }\n</style>\n</html>\n";
    let mut h = Harness::new().file("app.html", src);
    h.run();
    let grid = h.ed.last_grid.as_ref().expect("grid");
    // Row 2: `  .a { color: #ff0000; }` -> `#` is at col 14.
    assert_eq!(grid.cell(14, 2).text.as_str(), "#");
    let shown = |r, g, b| Some(approximate((r, g, b), ColorDepth::TwoFiftySix));
    assert_eq!(grid.cell(14, 2).style.bg, shown(255, 0, 0));
    assert_eq!(grid.cell(14, 2).style.fg, shown(255, 255, 255));

    let mut h = Harness::new()
        .set("mhtml-ts-mode-css-fontify-colors", "nil")
        .file("app.html", src);
    h.run();
    let grid = h.ed.last_grid.as_ref().expect("grid");
    assert_eq!(grid.cell(14, 2).style.bg, None);
}

#[test]
fn mhtml_mode_line_tracks_html_css_js_and_jsdoc() {
    let src = "\
<html>
  <style>
    .a { color: red; }
  </style>
  <script>
    /** @param x */
    const y = 1;
  </script>
</html>
";
    let mut h = Harness::new().file("app.html", src);
    h.run();
    assert!(h.screen().contains("(HTML+)"), "{}", h.screen());

    // Inside <style> -> HTML+CSS.
    h.ed.set_point(src.find(".a").unwrap());
    h.ed.redisplay();
    assert!(h.screen().contains("(HTML+CSS)"), "{}", h.screen());

    // Inside /** @param x */ JSDoc comment -> HTML+ (Emacs's mode-line cond
    // only appends "JS" for 'javascript and "CSS" for 'css; 'jsdoc shows HTML+).
    h.ed.set_point(src.find("@param").unwrap());
    h.ed.redisplay();
    assert!(h.screen().contains("(HTML+)"), "{}", h.screen());

    // Inside JS code -> HTML+JS.
    h.ed.set_point(src.find("const y").unwrap());
    h.ed.redisplay();
    assert!(h.screen().contains("(HTML+JS)"), "{}", h.screen());
}

#[test]
fn css_cycle_color_format_converts_rgb_and_rgba_cleanly() {
    // Cannot be covered by a css-ts-mode batch oracle case because Emacs's
    // `css--rgb-to-named-color-or-hex` executes two `(kill-sexp)` calls;
    // deleting `rgb` breaks tree-sitter-css's `arguments` node and leaves
    // `, g, b)` behind in css-ts-mode. Here we verify clean replacement
    // matching Emacs's `css-mode`.
    let src = "\
.a { color: rgb(0, 0, 255); }
.b { color: rgba(255, 0, 0, 0.5); }
.c { color: rgb(1, 2, 3); }
";
    let mut h = Harness::new().file("style.css", src);
    h.ed.set_point(src.find("rgb(0").unwrap());
    h.type_keys("C-c C-f");
    assert_eq!(h.ed.point(), src.find("rgb(0").unwrap());

    let p = h.text().find("rgba(").unwrap() + 4;
    h.ed.set_point(p);
    h.type_keys("C-c C-f");

    let p = h.text().find("rgb(1").unwrap() + 6;
    h.ed.set_point(p);
    h.type_keys("C-c C-f");

    assert_eq!(
        h.text(),
        ".a { color: blue; }\n.b { color: #ff000080; }\n.c { color: #010203; }\n"
    );
}

#[test]
fn ret_indents_unclosed_css_and_mhtml_blocks() {
    let mut h = Harness::new()
        .set("indent-tabs-mode", "nil")
        .file("style.css", "");
    h.type_keys(".card SPC { RET color: SPC red; RET }");
    assert_eq!(h.text(), ".card {\n    color: red;\n}");

    let mut h = Harness::new().set("indent-tabs-mode", "nil").file(
        "app.html",
        "<html>\n  <script>\n    function f() {\n  </script>\n</html>\n",
    );
    let pos = h.text().find("function f() {").unwrap() + "function f() {".len();
    h.ed.set_point(pos);
    // `mhtml-ts-mode`'s electric-indent-chars is `\n` only (inherited from
    // `html-ts-mode`), so RET indents the body while `{` is still unclosed
    // and TAB aligns `}` once typed.
    h.type_keys("RET return SPC 1; RET } TAB");
    assert_eq!(
        h.text(),
        "<html>\n  <script>\n    function f() {\n        return 1;\n    }\n  </script>\n</html>\n"
    );
}

#[test]
fn embedded_code_is_indented_by_its_language_offset() {
    // Emacs has `css-indent-offset` and `js-indent-level` for these, and
    // noel the two languages' `indent-offset`.
    let src = "\
<html>
  <style>
.a {
color: red;
}
  </style>
  <script>
function f() {
return 1;
}
  </script>
</html>
";
    let mut h = Harness::new()
        .set("indent-tabs-mode", "nil")
        .file("app.html", src);
    // As the config's `[language.css]` and `[language.javascript]` do.
    for (language, offset) in [("css", 8), ("javascript", 3)] {
        h.ed.settings
            .user_language
            .entry(language.to_string())
            .or_default()
            .insert(SettingId::IndentOffset, Value::Int(offset));
    }
    h.type_keys("C-x h TAB");
    assert_eq!(
        h.text(),
        "\
<html>
  <style>
    .a {
            color: red;
    }
  </style>
  <script>
    function f() {
       return 1;
    }
  </script>
</html>
"
    );
}

#[test]
fn filling_in_embedded_code_is_its_language() {
    // In mhtml-ts-mode Emacs fills here as it fills HTML, the paragraph
    // as text: the comment's lines and the code below them become one
    // line, the code part of the comment. noel fills the comment as
    // css-ts-mode and js-ts-mode do, and leaves the code.
    let words = "aaaa bbbb cccc dddd eeee ffff gggg hhhh iiii jjjj kkkk llll mmmm";
    let src = format!(
        "<style>\n  /* {words} nnnn oooo */\n  .a {{ color: red; }}\n</style>\n\
         <script>\n  // {words} nnnn oooo\n  let a = 1;\n</script>\n"
    );
    let mut h = Harness::new().file("app.html", &src);
    h.ed.set_point(src.find("oooo").unwrap());
    h.type_keys("M-x fill-paragraph RET");
    h.ed.set_point(h.text().rfind("oooo").unwrap());
    h.type_keys("M-q");
    assert_eq!(
        h.text(),
        format!(
            "<style>\n  /* {words}\n     nnnn oooo */\n  .a {{ color: red; }}\n</style>\n\
             <script>\n  // {words}\n  // nnnn oooo\n  let a = 1;\n</script>\n"
        )
    );
    // And code is left alone, where Emacs joins the statements.
    h.ed.set_point(h.text().find("let a").unwrap());
    let before = h.text();
    h.type_keys("M-x fill-paragraph RET");
    assert_eq!(h.text(), before);
}

#[test]
fn a_long_script_is_indented_alike_all_the_way() {
    // Each batch of 400 lines is worked out before any of its lines is
    // changed, and a line goes by the lines before it where they are
    // going to be: in its own batch, and in the ones already indented.
    let function = |i: usize, [a, b, c, d]: [&str; 4]| {
        format!("{a}function f{i}(x) {{\n{b}if (x) {{\n{c}return [x,\n{d}x];\n{b}}}\n{a}}}\n")
    };
    let mut src = String::from("<html>\n<script>\n");
    let mut want = String::from("<html>\n  <script>\n");
    for i in 0..150 {
        src += &function(i, ["   ", "", "         ", " "]);
        want += &function(i, ["    ", "        ", "            ", "                "]);
    }
    src += "</script>\n</html>\n";
    want += "  </script>\n</html>\n";
    assert!(src.lines().count() > 2 * 400);
    let mut h = Harness::new()
        .set("indent-tabs-mode", "nil")
        .file("app.html", &src);
    h.type_keys("C-x h TAB");
    assert_eq!(h.text(), want);
}

// The pinned Emacs has no built-in ERB, Vue or Svelte tree-sitter
// modes. Exercise detection, parser selection and commands headlessly.
#[test]
fn template_modes() {
    use noel_syntax::Lang;
    for (file, name, mode, code, lang) in [
        (
            "index.html.erb",
            "ERB",
            "erb-ts-mode",
            "<p><%= @user %></p>",
            Lang::Ruby,
        ),
        (
            "App.vue",
            "Vue",
            "vue-ts-mode",
            "<script lang='ts'>let user: string</script>",
            Lang::TypeScript,
        ),
        (
            "+page.svelte",
            "Svelte",
            "svelte-ts-mode",
            "<script>let user;</script>",
            Lang::JavaScript,
        ),
    ] {
        let src = format!("{code}\n<style>p {{color: red;}}</style>\n");
        let mut h = Harness::new().file(file, &src);
        h.run();
        assert!(h.screen().contains(&format!("({name})")), "{}", h.screen());
        assert_eq!(h.ed.lang_at(src.find("user").unwrap()), Some(lang));
        assert_eq!(h.ed.lang_at(src.find("color").unwrap()), Some(Lang::Css));
        assert_eq!(h.ed.cur().mode.command(), mode);
    }
}

#[test]
fn template_indent_region() {
    for (file, src) in [
        (
            "index.html.erb",
            "<ul>\n  <% @users.each do |user| %>\n    <li><%= user %></li>\n  <% end %>\n</ul>\n",
        ),
        (
            "app.vue",
            "<template>\n  <div>\n    {{ value }}\n  </div>\n</template>\n<script setup lang=\"ts\">\n  const value: number = 42\n</script>\n",
        ),
        (
            "app.svelte",
            "<main>\n  {#if visible}\n    <p>{label}</p>\n  {:else}\n    <p>None</p>\n  {/if}\n</main>\n",
        ),
    ] {
        let flat = src
            .lines()
            .map(|l| format!("{}\n", l.trim_start()))
            .collect::<String>();
        let mut h = Harness::new().file(file, &flat);
        h.type_keys("C-x h C-M-\\");
        assert_eq!(h.text(), src, "{file}");
    }
}

#[test]
fn template_expression_motion() {
    for (file, src) in [
        ("view.erb", "<p><%= sum(1, 2) %></p>"),
        ("view.vue", "<template>{{ sum(1, 2) }}</template>"),
        ("view.svelte", "<p>{sum(1, 2)}</p>"),
    ] {
        let mut h = Harness::new().file(file, src);
        let at = src.find('(').unwrap();
        h.ed.set_point(at);
        h.type_keys("C-M-n");
        assert_eq!(h.ed.point(), at + 6, "{file}");
        h.type_keys("C-M-p");
        assert_eq!(h.ed.point(), at, "{file}");
        h.type_keys("C-M-d");
        assert_eq!(h.ed.point(), at + 1, "{file}");
        h.type_keys("C-M-u");
        assert_eq!(h.ed.point(), at, "{file}");
    }
}

#[test]
fn template_open_blocks_indent_on_return() {
    for (file, src) in [
        ("view.erb", "<% if visible %>"),
        ("view.vue", "<template>"),
        ("view.svelte", "{#if visible}"),
    ] {
        let mut h = Harness::new().file(file, src);
        h.type_keys("M-> RET");
        assert_eq!(h.text(), format!("{src}\n  "), "{file}");
    }
}

// The oracle has no Vue or Svelte modes and doesn't parse script and
// style elements in HEEx as JS and CSS.
#[test]
fn template_comments_at_embedded_expressions() {
    use noel_syntax::Lang;
    for (file, src, lang, result) in [
        (
            "a.erb",
            "<p><%= @item %></p>",
            Lang::Ruby,
            "<p><%= @item # ok\n %></p>",
        ),
        (
            "a.vue",
            "<template>{{ item }}</template>",
            Lang::JavaScript,
            "<template>{{ item /* ok */ }}</template>",
        ),
        (
            "a.svelte",
            "<script lang=\"ts\">let item = 42;</script><p>{item}</p>",
            Lang::TypeScript,
            "<script lang=\"ts\">let item = 42;</script><p>{item /* ok */}</p>",
        ),
        (
            "a.heex",
            "<p>{@item}</p>",
            Lang::Elixir,
            "<p>{@item}</p> <!-- ok -->",
        ),
    ] {
        let mut h = Harness::new().file(file, src);
        h.run();
        let p = src.rfind("item").unwrap();
        assert_eq!(h.ed.lang_at(p), Some(lang));
        h.ed.set_point(p);
        h.type_keys("M-; o k");
        assert_eq!(h.text(), result);
        assert_ne!(h.ed.lang_at(1), Some(lang));
    }
}

#[test]
fn heex_script_and_style_blocks_use_their_own_indentation() {
    use noel_syntax::Lang;
    let src = "<script>\nfunction greet() {\nreturn 42;\n}\n</script>\n<style>\np {\ncolor: red;\n}\n</style>\n";
    let mut h = Harness::new().file("a.heex", src);
    h.run();
    for (needle, lang) in [
        ("return", Lang::JavaScript),
        ("color", Lang::Css),
        ("</style>", Lang::Heex),
    ] {
        assert_eq!(
            h.ed.lang_at(src.find(needle).unwrap()),
            Some(lang),
            "{needle}"
        );
    }
    h.type_keys("C-x h C-M-\\");
    assert_eq!(
        h.text(),
        "<script>\n  function greet() {\n    return 42;\n  }\n</script>\n<style>\n  p {\n    color: red;\n  }\n</style>\n"
    );
}

// No ERB mode in the oracle. In an ERB comment the fourth byte can
// be in the middle of a character (narrowed fuzz seed 741736).
#[test]
fn transpose_in_an_erb_comment_with_a_multibyte_prefix() {
    let content = include_str!("../../noel-syntax/tests/indent/samples/users.html.erb");
    let mut h = Harness::new().file("users.html.erb", content);
    let begin = content.find("mment").unwrap();
    let end = content.rfind("end").unwrap() + 2;
    h.ed.cur_mut().text.narrow(begin..end);
    h.type_keys("M-b M-{ M-b é");
    let _ =
        noel_core::commands::sexp::transpose_sexps(&mut h.ed, noel_core::command::PrefixArg::None);
    assert!(h.text().starts_with(&content[..begin]));
    assert!(h.text().ends_with(&content[end..]));
}

// The batch harness cannot begin a case inside a restriction. Seed
// 2027313036 cuts through an embedded CSS rule at the accessible end.
#[test]
fn reindent_narrowed_style_rule() {
    let content = include_str!("../../noel-syntax/tests/indent/samples/List.vue");
    let mut h = Harness::with_size(150, 8).file("List.vue", content);
    let begin = content.find("te>\n<script").unwrap();
    let end = content.find("red;").unwrap() + 1;
    h.ed.cur_mut().text.narrow(begin..end);
    h.run();
    h.type_keys("M-< M-t C-x ]");
    let before = h.text();
    h.type_keys("M-q");
    assert_eq!(h.ed.leaked_markers(h.ed.current), 0);
    assert_eq!(h.text(), before);
    assert_eq!(h.ed.text_len(), end);
}

// Vue and the lifetime of temporary markers aren't visible to the oracle.
#[test]
fn filling_a_read_only_style_rule_releases_its_markers() {
    let content = "<style>p { color: red; }</style>\n";
    let mut h = Harness::new().file("List.vue", content);
    let p = content.find("red").unwrap();
    h.ed.set_point(p);
    h.type_keys("C-x C-q M-q");
    assert!(h.message().is_some_and(|m| m.contains("read-only")));
    assert_eq!(h.ed.leaked_markers(h.ed.current), 0);
    assert_eq!(h.text(), content);
    assert_eq!(h.point(), p);
}
