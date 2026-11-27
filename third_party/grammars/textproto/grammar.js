// https://protobuf.dev/reference/protobuf/textformat-spec/

// noel: a decimal literal, and an exponent, for `float`'s one token.
const DEC = /0|[1-9][0-9]*/;
const EXP = /[Ee][-+]?[0-9]+/;

module.exports = grammar({
  name: 'textproto',

  rules: {
    // noel: the file, which may be empty or only comments. Upstream had
    // two rules named `message`, of which JavaScript kept the second,
    // `repeat1`, so an empty file was an error.
    document: $ => repeat($.field),

    field: $ => choice($.message_field, $.scalar_field),

    message_field: $ => seq(
      $.field_name,
      optional(":"),
      choice($.message_value, $.message_list),
      optional(choice(";", ",")),
    ),

    scalar_field: $ => seq(
      $.field_name,
      ":",
      choice(
	$.scalar_value,
	$.scalar_list,
      ),
      optional(choice(";", ",")),
    ),

    message: $ => repeat1($.field),

    // noel: the brackets here and below are plain tokens, `{` rather
    // than upstream's named `open_squiggly`, as noel's indentation and
    // every other grammar have them.
    message_value: $ => choice(
      seq(
	'{',
	optional($.message),
	'}',
      ),
      seq(
	'<',
	optional($.message),
	'>',
      )
    ),

    message_list: $ => prec(2, seq(
      '[',
      optional(
	seq(
	  $.message_value,
	  repeat(
	    seq(
	      ",",
	      $.message_value,
	    ),
	  ),
	),
      ),
      ']',
    )),

    field_name: $ => choice(
      $.extension_name,
      $.any_name,
      $.identifier,
    ),

    extension_name: $ => seq(
      '[',
      $.type_name,
      ']',
    ),

    any_name: $ => seq(
      '[',
      $.domain,
      "/",
      $.type_name,
      ']',
    ),

    type_name: $ => seq(
      $.identifier,
      repeat(choice(".", $.identifier)),
    ),
    domain: $ => seq(
      $.identifier,
      repeat(choice(".", $.identifier)),
    ),

    identifier: $ => /[A-Za-z_][A-Za-z0-9_]*/,
    signed_identifier: $ => seq(
      "-",
      $.identifier,
    ),

    scalar_value: $ => choice(
      repeat1($.string),
      $.identifier,
      $.signed_identifier,
      $.number,
    ),

    scalar_list: $ => prec(1, seq(
      '[',
      optional(
	seq(
	  $.scalar_value,
	  repeat(seq(",", $.scalar_value)),
	),
      ),
      ']',
    )),

    string: $ => choice(
      $.single_string,
      $.double_string,
    ),

    single_string: $ => seq(
      "'",
      repeat(choice(
	$.string_escape,
	$.single_string_contents,
      )),
      "'",
    ),

    double_string: $ => seq(
      '"',
      repeat(choice(
	$.string_escape,
	$.double_string_contents,
      )),
      '"',
    ),

    // noel: a string's text and escapes are immediate tokens, so that
    // spaces and a `#` after an escape are the string's, not skipped
    // and not a comment.
    single_string_contents: $ => token.immediate(prec(1, /[^\n'\\]+/)),
    double_string_contents: $ => token.immediate(prec(1, /[^\n"\\]+/)),

    // noel: one token. Upstream's had no `\\`, which ended a string at
    // the wrong quote, gave `\U0010FFFF` seven digits, and took one
    // digit of an octal or hex escape.
    string_escape: $ => token.immediate(seq("\\", choice(
      /[abfnrtv?\\'"]/,
      /[0-7]{1,3}/,
      /x[0-9A-Fa-f]{1,2}/,
      /u[0-9A-Fa-f]{4}/,
      /U000[0-9A-Fa-f]{5}/,
      /U0010[0-9A-Fa-f]{4}/,
    ))),

    // noel: the sign once, before any kind of number.
    number: $ => seq(
      optional('-'),
      choice(
	$.dec_int,
	$.oct_int,
	$.hex_int,
	$.float,
      ),
    ),

    dec_int: $ => choice(
      "0",
      /[1-9][0-9]*/,
    ),
    oct_int: $ => /0[0-7]+/,
    hex_int: $ => /0[Xx][0-9A-Fa-f]+/,

    // noel: one token. Upstream's was a sequence whose exponent and `f`
    // suffix lost to `identifier`, so `1e5` and `1.5f` were errors.
    float: $ => token(choice(
      seq(".", /[0-9]+/, optional(EXP), optional(/[Ff]/)),
      seq(DEC, ".", /[0-9]*/, optional(EXP), optional(/[Ff]/)),
      seq(DEC, EXP, optional(/[Ff]/)),
      seq(DEC, /[Ff]/),
    )),

    comment: $ => seq('#', /.*/)
  },

  extras: $ => [
    /\s/,
    $.comment,
  ],
  precedences: $ => [
    ["message_list", "scalar_list"],
  ],
});
