// https://go.dev/ref/mod#go-work-file-grammar

// noel: a directive's block, `(` and a newline, then lines, then `)`.
// Go also accepts an empty block on one line, `use ()`.
function block($, rule) {
  return seq("(", optional(seq("\n", repeat(rule))), ")", $._newline);
}

module.exports = grammar({
  name: "gowork",

  // noel: the end of a line, which the end of the file may stand in for
  // (src/scanner.c).
  externals: ($) => [$._newline],

  extras: ($) => [$.comment, /\s/],

  rules: {
    source_file: ($) => repeat($._directive),

    _directive: ($) =>
      choice(
        $.go_directive,
        $.toolchain_directive,
        $.godebug_directive,
        $.use_directive,
        $.replace_directive,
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

    // noel: exclude `(`, `)`, quotes, and `//` from unquoted identifiers
    // so `use ()`, quoted paths, and comments without spaces after `//`
    // aren't read as paths, while `.` and `/abs/path` still parse.
    _identifier: ($) =>
      token(/([^\s,\[\]()"`/]|\/[^/\s,\[\]()"`])[^\s,\[\]()"`]*/),

    _string_or_ident: ($) => choice($._string_literal, $._identifier),

    module_path: ($) => $._string_or_ident,
    go_version: ($) => $._string_or_ident,
    version: ($) => $._string_or_ident,

    go_directive: ($) => seq("go", $.go_version, $._newline),

    // noel: Go 1.21 `toolchain` directive.
    toolchain_directive: ($) =>
      seq("toolchain", field("name", $.toolchain_name), $._newline),

    toolchain_name: ($) => $._string_or_ident,

    // noel: Go 1.23 `godebug key=value`, alone or in a block. Go reads
    // the setting as one word, so there is no space around the `=`.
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

    use_directive: ($) =>
      seq(
        "use",
        choice($.use_spec, block($, $.use_spec)),
      ),

    use_spec: ($) => seq($.file_path, $._newline),

    // noel: Go accepts quoted paths too (`use "./my mod"`).
    file_path: ($) => $._string_or_ident,

    comment: ($) => seq("//", /.*/),
  },
});
