// https://golang.org/ref/mod#go-mod-file-grammar

// gmacs: a directive's block, `(` and a newline, then lines, then `)`.
// Go also accepts an empty block on one line, `require ()`.
function block($, rule) {
  return seq("(", optional(seq("\n", repeat(rule))), ")", $._newline);
}

module.exports = grammar({
  name: "gomod",

  // gmacs: the end of a line, which the end of the file may stand in for
  // (src/scanner.c).
  externals: ($) => [$._newline],

  extras: ($) => [$.comment, /\s/],

  rules: {
    source_file: ($) => repeat($._directive),

    _directive: ($) =>
      choice(
        $.module_directive,
        $.go_directive,
        $.godebug_directive,
        $.tool_directive,
        $.toolchain_directive,
        $.require_directive,
        $.exclude_directive,
        $.replace_directive,
        $.retract_directive,
        $.ignore_directive,
      ),

    _string_literal: ($) =>
      choice($.raw_string_literal, $.interpreted_string_literal),

    raw_string_literal: ($) => token(seq("`", repeat(/[^`]/), "`")),

    interpreted_string_literal: ($) =>
      seq(
        '"',
        repeat(
          choice(token.immediate(prec(1, /[^"\n\\]+/)), $.escape_sequence),
        ),
        '"',
      ),

    escape_sequence: ($) =>
      token.immediate(
        seq(
          "\\",
          choice(
            /[^xuU]/,
            /\d{2,3}/,
            /x[0-9a-fA-F]{2,}/,
            /u[0-9a-fA-F]{4}/,
            /U[0-9a-fA-F]{8}/,
          ),
        ),
      ),

    // gmacs: not starting with `(` either, so that `require ()` is an
    // empty block rather than a module named `()`.
    _identifier: ($) => token(/[^\s,\[\]/(][^\s,\[\]]+/),

    _string_or_ident: ($) => choice($._string_literal, $._identifier),

    module_path: ($) => $._string_or_ident,
    go_version: ($) => $._string_or_ident,
    version: ($) => $._string_or_ident,
    tool: ($) => $._string_or_ident,

    module_directive: ($) =>
      seq(
        "module",
        choice(
          seq($.module_path, $._newline),
          seq("(", "\n", $.module_path, "\n", ")", $._newline),
        ),
      ),

    go_directive: ($) => seq("go", $.go_version, $._newline),

    // Go 1.23: `godebug key=value`, alone or in a block. Go reads the
    // setting as one word, so there is no space around the `=`.
    godebug_directive: ($) =>
      seq(
        "godebug",
        choice($.godebug_spec, block($, $.godebug_spec)),
      ),

    godebug_spec: ($) =>
      seq(
        field("key", $.godebug_key),
        token.immediate("="),
        field("value", $.godebug_value),
        $._newline,
      ),

    godebug_key: () => /[^\s=,"'`\/()][^\s=,"'`]*/,

    godebug_value: () => token.immediate(/[^\s,"'`]+/),

    toolchain_directive: ($) =>
      seq("toolchain", field("name", $.toolchain_name), $._newline),

    toolchain_name: ($) => $._string_or_ident,

    require_directive: ($) =>
      seq(
        "require",
        choice($.require_spec, block($, $.require_spec)),
      ),

    require_spec: ($) => seq($.module_path, $.version, $._newline),

    exclude_directive: ($) =>
      seq(
        "exclude",
        choice($.exclude_spec, block($, $.exclude_spec)),
      ),

    exclude_spec: ($) => seq($.module_path, $.version, $._newline),

    replace_directive: ($) =>
      seq(
        "replace",
        choice($.replace_spec, block($, $.replace_spec)),
      ),

    replace_spec: ($) =>
      choice(
        seq($.module_path, optional($.version), "=>", $.file_path, $._newline),
        seq(
          $.module_path,
          optional($.version),
          "=>",
          $.module_path,
          $.version,
          $._newline,
        ),
      ),

    tool_directive: ($) =>
      seq(
        "tool",
        choice(seq($.tool, $._newline), block($, seq($.tool, $._newline))),
      ),

    file_path: ($) => $._identifier,

    retract_directive: ($) =>
      seq(
        "retract",
        choice(block($, $.retract_spec), $.retract_spec),
      ),

    retract_spec: ($) =>
      seq(
        choice(seq("[", $.version, prec(1, ","), $.version, "]"), $.version),
        $._newline,
      ),

    ignore_directive: ($) =>
      seq(
        "ignore",
        choice(block($, $.ignore_spec), $.ignore_spec),
      ),

    ignore_spec: ($) => seq($.file_path, $._newline),

    comment: ($) => seq("//", /.*/),
  },
});
