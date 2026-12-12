#include "tree_sitter/alloc.h"
#include "tree_sitter/parser.h"

#include <string.h>
#include <wctype.h>

enum TokenType {
    SEMI,
    CLASS_MEMBER_SEMI,
    BLOCK_COMMENT,
    NOT_IS,
    IN,
    Q_DOT,
    MULTILINE_STRING_CONTENT,
    CONSTRUCTOR,
    GET,
    SET,
    DOLLAR,
    // noel: context parameters and multi-dollar strings
    CONTEXT,
    TYPE_CONTEXT,
    STRING_PREFIX,
    DOLLAR_STRING_CONTENT,
    DOLLAR_INTERPOLATION,
    DOLLAR_INTERPOLATION_BRACE,
    DOLLAR_STRING_END,
    DOLLAR_MULTILINE_STRING_END,
    ACCESSOR,
};

#define MAX_WORD_SIZE 16
#define MAX_WORDS 16

static inline void advance(TSLexer *lexer) { lexer->advance(lexer, false); }

static inline void skip(TSLexer *lexer) { lexer->advance(lexer, true); }

static bool scan_word(TSLexer *lexer, const char *const word) {
    for (uint8_t i = 0; word[i] != '\0'; i++) {
        if (lexer->lookahead != word[i]) {
            return false;
        }
        skip(lexer);
    }
    return true;
}

// noel: the multi-dollar strings (`$$"..."`) the scanner is inside, the
// innermost last: how many dollars an interpolation takes, and whether the
// string is a multiline one.
#define MAX_STRINGS 32

typedef struct {
    uint8_t dollars;
    uint8_t multiline;
} DollarString;

typedef struct {
    uint32_t len;
    DollarString strings[MAX_STRINGS];
} Scanner;

static bool is_word_start(int32_t c) { return iswalpha(c) || c == '_'; }

static bool is_word(int32_t c) { return iswalnum(c) || c == '_'; }

// noel: whether `word` is one of `words`, a NULL-terminated list.
static bool one_of(const char *word, const char *const *words) {
    for (; *words != NULL; words++) {
        if (strcmp(word, *words) == 0) {
            return true;
        }
    }
    return false;
}

// noel: modifiers that can come before `constructor`, `get` or `set`.
static const char *const MODIFIERS[] = {
    "public",      "private",  "protected", "internal", "abstract", "final",  "open",   "override", "lateinit", "vararg",
    "noinline",    "crossinline", "external", "suspend", "inline",  "actual", "expect", NULL,
};

// noel: the words that can follow the parameter list of a `context(...)`.
static const char *const DECLARATION_WORDS[] = {
    "public",   "private", "protected",  "internal", "abstract", "final",     "open",     "override", "lateinit",
    "external", "suspend", "inline",     "actual",   "expect",   "enum",      "sealed",   "annotation", "data",
    "inner",    "value",   "tailrec",    "operator", "infix",    "const",     "class",    "interface", "fun",
    "val",      "var",     "object",     "typealias", "context", "constructor", NULL,
};

// noel: skip a word into `word`, cut to `MAX_WORD_SIZE - 1` characters.
static void skip_word(TSLexer *lexer, char word[MAX_WORD_SIZE]) {
    uint8_t len = 0;
    while (is_word(lexer->lookahead)) {
        if (len < MAX_WORD_SIZE - 1) {
            word[len++] = lexer->lookahead < 128 ? (char)lexer->lookahead : '?';
        }
        advance(lexer);
    }
    word[len] = '\0';
}

// noel: skip the comment whose `/` has been skipped. False if it isn't one.
static bool skip_comment(TSLexer *lexer) {
    if (lexer->lookahead == '/') {
        while (!lexer->eof(lexer) && lexer->lookahead != '\n') {
            advance(lexer);
        }
        return true;
    }
    if (lexer->lookahead != '*') {
        return false;
    }
    advance(lexer);
    unsigned depth = 1;
    while (depth > 0 && !lexer->eof(lexer)) {
        int32_t c = lexer->lookahead;
        advance(lexer);
        if (c == '*' && lexer->lookahead == '/') {
            advance(lexer);
            depth--;
        } else if (c == '/' && lexer->lookahead == '*') {
            advance(lexer);
            depth++;
        }
    }
    return true;
}

// noel: skip whitespace and comments. False at a `/` that starts no comment.
static bool skip_blanks(TSLexer *lexer) {
    for (;;) {
        while (iswspace(lexer->lookahead)) {
            advance(lexer);
        }
        if (lexer->lookahead != '/') {
            return true;
        }
        advance(lexer);
        if (!skip_comment(lexer)) {
            return false;
        }
    }
}

// noel: skip a string or character literal, at its opening quote.
static void skip_quoted(TSLexer *lexer) {
    int32_t quote = lexer->lookahead;
    advance(lexer);
    if (quote == '"' && lexer->lookahead == '"') {
        advance(lexer);
        if (lexer->lookahead != '"') {
            return;
        }
        unsigned quotes = 0;
        advance(lexer);
        while (!lexer->eof(lexer)) {
            if (lexer->lookahead == '"') {
                quotes++;
            } else if (quotes >= 3) {
                return;
            } else {
                quotes = 0;
            }
            advance(lexer);
        }
        return;
    }
    while (!lexer->eof(lexer) && lexer->lookahead != quote && lexer->lookahead != '\n') {
        if (lexer->lookahead == '\\') {
            advance(lexer);
        }
        advance(lexer);
    }
    if (lexer->lookahead == quote) {
        advance(lexer);
    }
}

typedef struct {
    bool closed;
    // Whether there is nothing between the parentheses.
    bool empty;
    // Whether the first thing in them can start a parameter.
    bool parameter;
    // Whether something follows a comma outside nested brackets.
    bool many;
} Parens;

// noel: skip a parenthesized list, at its `(`, and the blanks after it.
static Parens skip_parens(TSLexer *lexer) {
    Parens parens = {false, true, false, false};
    unsigned depth = 0;
    bool comma = false;
    while (!lexer->eof(lexer)) {
        int32_t c = lexer->lookahead;
        if (iswspace(c)) {
            advance(lexer);
            continue;
        }
        if (c == '/') {
            advance(lexer);
            if (!skip_comment(lexer)) {
                parens.empty = false;
            }
            continue;
        }
        if (c == ')' || c == ']' || c == '}') {
            advance(lexer);
            if (--depth == 0) {
                parens.closed = c == ')';
                return parens;
            }
            continue;
        }
        if (depth > 0) {
            if (parens.empty) {
                parens.parameter = is_word_start(c) || c == '@' || c == '`';
            }
            parens.empty = false;
            parens.many |= comma;
        }
        if (c == '(' || c == '[' || c == '{') {
            depth++;
        }
        if (c == '"' || c == '\'') {
            skip_quoted(lexer);
            continue;
        }
        comma = c == ',' && depth == 1;
        advance(lexer);
    }
    return parens;
}

// noel: skip an annotation, at its `@`.
static void skip_annotation(TSLexer *lexer) {
    advance(lexer);
    while (is_word(lexer->lookahead) || lexer->lookahead == '.' || lexer->lookahead == ':') {
        advance(lexer);
    }
    if (lexer->lookahead == '<') {
        while (!lexer->eof(lexer) && lexer->lookahead != '>' && lexer->lookahead != '\n') {
            advance(lexer);
        }
        advance(lexer);
    }
    if (lexer->lookahead == '(' || lexer->lookahead == '[') {
        skip_parens(lexer);
    }
}

// noel: whether a `get` or `set` that has been skipped is an accessor, not
// the start of a statement such as `get("/") { ... }` or `set(a, b)`. An
// accessor has a body after its parentheses, or no parentheses.
static bool is_accessor(TSLexer *lexer, bool setter) {
    while (lexer->lookahead == ' ' || lexer->lookahead == '\t') {
        advance(lexer);
    }
    if (lexer->lookahead != '(') {
        return lexer->eof(lexer) || iswspace(lexer->lookahead) || is_word_start(lexer->lookahead) ||
               lexer->lookahead == '@' || lexer->lookahead == ';' || lexer->lookahead == '}' ||
               lexer->lookahead == '/';
    }
    Parens parens = skip_parens(lexer);
    if (!parens.closed || (setter ? !parens.parameter || parens.many : !parens.empty) || !skip_blanks(lexer)) {
        return false;
    }
    if (lexer->lookahead == '=') {
        advance(lexer);
        return lexer->lookahead != '=';
    }
    return lexer->lookahead == '{' || lexer->lookahead == ':';
}

// noel: whether the context parameters that have been skipped belong to a
// declaration: a modifier, an annotation or a keyword follows.
static bool at_declaration(TSLexer *lexer) {
    if (lexer->lookahead == '@') {
        return true;
    }
    char word[MAX_WORD_SIZE];
    skip_word(lexer, word);
    return one_of(word, DECLARATION_WORDS);
}

// noel: whether the context parameters that have been skipped belong to a
// function type: `(A) -> B` or `R.(A) -> B` follows.
static bool at_function_type(TSLexer *lexer) {
    while (is_word(lexer->lookahead) || iswspace(lexer->lookahead) || lexer->lookahead == '.' ||
           lexer->lookahead == '<' || lexer->lookahead == '>' || lexer->lookahead == ',' || lexer->lookahead == '?' ||
           lexer->lookahead == '*') {
        advance(lexer);
    }
    if (lexer->lookahead != '(' || !skip_parens(lexer).closed || !skip_blanks(lexer) || lexer->lookahead != '-') {
        return false;
    }
    advance(lexer);
    return lexer->lookahead == '>';
}

// noel: scan inside a multi-dollar string.
static bool scan_dollar_string(Scanner *scanner, TSLexer *lexer, const bool *valid_symbols) {
    DollarString string = scanner->strings[scanner->len - 1];
    bool did_advance = false;
    lexer->result_symbol = DOLLAR_STRING_CONTENT;
    while (!lexer->eof(lexer)) {
        lexer->mark_end(lexer);
        if (lexer->lookahead == '$') {
            unsigned dollars = 0;
            while (lexer->lookahead == '$') {
                advance(lexer);
                dollars++;
                // The dollars over the string's count are text.
                if (dollars == 1 && !did_advance) {
                    lexer->mark_end(lexer);
                }
            }
            bool brace = lexer->lookahead == '{';
            if (dollars < string.dollars || !(brace || is_word_start(lexer->lookahead) || lexer->lookahead == '`')) {
                did_advance = true;
                continue;
            }
            if (did_advance || dollars > string.dollars) {
                return true;
            }
            if (brace) {
                advance(lexer);
            }
            lexer->mark_end(lexer);
            lexer->result_symbol = brace ? DOLLAR_INTERPOLATION_BRACE : DOLLAR_INTERPOLATION;
            return valid_symbols[lexer->result_symbol];
        }
        if (lexer->lookahead == '"') {
            if (!string.multiline) {
                if (did_advance) {
                    return true;
                }
                advance(lexer);
                lexer->mark_end(lexer);
                lexer->result_symbol = DOLLAR_STRING_END;
                scanner->len--;
                return valid_symbols[DOLLAR_STRING_END];
            }
            unsigned quotes = 0;
            while (lexer->lookahead == '"') {
                advance(lexer);
                quotes++;
                // The quotes before the last three are text.
                if (quotes == 1 && !did_advance) {
                    lexer->mark_end(lexer);
                }
            }
            if (quotes < 3) {
                did_advance = true;
                continue;
            }
            if (did_advance || quotes > 3) {
                return true;
            }
            lexer->mark_end(lexer);
            lexer->result_symbol = DOLLAR_MULTILINE_STRING_END;
            scanner->len--;
            return valid_symbols[DOLLAR_MULTILINE_STRING_END];
        }
        if (!string.multiline && (lexer->lookahead == '\\' || lexer->lookahead == '\n')) {
            return did_advance;
        }
        advance(lexer);
        did_advance = true;
    }
    lexer->mark_end(lexer);
    return did_advance;
}

void *tree_sitter_kotlin_external_scanner_create() { return ts_calloc(1, sizeof(Scanner)); }

void tree_sitter_kotlin_external_scanner_destroy(void *payload) { ts_free(payload); }

unsigned tree_sitter_kotlin_external_scanner_serialize(void *payload, char *buffer) {
    Scanner *scanner = payload;
    unsigned size = scanner->len * sizeof(DollarString);
    memcpy(buffer, scanner->strings, size);
    return size;
}

void tree_sitter_kotlin_external_scanner_deserialize(void *payload, const char *buffer, unsigned length) {
    Scanner *scanner = payload;
    scanner->len = length / sizeof(DollarString);
    if (length > 0) {
        memcpy(scanner->strings, buffer, length);
    }
}

bool tree_sitter_kotlin_external_scanner_scan(void *payload, TSLexer *lexer, const bool *valid_symbols) {
    Scanner *scanner = payload;
    // noel: recovering from an error, when every symbol is valid, the rest
    // of the file isn't a string.
    bool recovering = valid_symbols[MULTILINE_STRING_CONTENT] && valid_symbols[SEMI];

    if (valid_symbols[DOLLAR_STRING_CONTENT] && !recovering && scanner->len > 0) {
        return scan_dollar_string(scanner, lexer, valid_symbols);
    }

    // noel: the `$` of `$name` in any other string.
    if (valid_symbols[DOLLAR_INTERPOLATION] && !recovering && lexer->lookahead == '$') {
        advance(lexer);
        lexer->mark_end(lexer);
        lexer->result_symbol = DOLLAR_INTERPOLATION;
        return is_word_start(lexer->lookahead) || lexer->lookahead == '`';
    }

    if (valid_symbols[MULTILINE_STRING_CONTENT] && !recovering) {
        bool did_advance = false;
        lexer->result_symbol = MULTILINE_STRING_CONTENT;
        while (!lexer->eof(lexer)) {
            switch (lexer->lookahead) {
                case '$':
                    lexer->mark_end(lexer);
                    advance(lexer);
                    if (is_word_start(lexer->lookahead) || lexer->lookahead == '`' || lexer->lookahead == '{') {
                        return did_advance;
                    }
                    did_advance = true;
                    break;
                case '"': {
                    lexer->mark_end(lexer);
                    // noel: the last 3 quotes end the string, and those
                    // before them are text, a token each.
                    unsigned quotes = 0;
                    while (lexer->lookahead == '"') {
                        advance(lexer);
                        quotes++;
                        if (quotes == 1 && !did_advance) {
                            lexer->mark_end(lexer);
                        }
                    }
                    if (quotes >= 3) {
                        return did_advance || quotes > 3;
                    }
                    did_advance = true;
                    break;
                }
                default:
                    advance(lexer);
                    did_advance = true;
                    break;
            }
        }
    }

    if (valid_symbols[SEMI] || valid_symbols[CLASS_MEMBER_SEMI]) {
        lexer->result_symbol = valid_symbols[SEMI] ? SEMI : CLASS_MEMBER_SEMI;
        lexer->mark_end(lexer);
        bool saw_newline = false;
        for (;;) {
            if (lexer->eof(lexer)) {
                return true;
            }

            if (lexer->lookahead == ';') {
                advance(lexer);
                lexer->mark_end(lexer);
                return true;
            }

            if (!iswspace(lexer->lookahead)) {
                break;
            }

            if (lexer->lookahead == '\n') {
                skip(lexer);
                saw_newline = true;
                break;
            }

            if (lexer->lookahead == '\r') {
                skip(lexer);

                if (lexer->lookahead == '\n') {
                    skip(lexer);
                }

                saw_newline = true;
                break;
            }

            skip(lexer);
        }

        // Skip whitespace and comments
        while (iswspace(lexer->lookahead)) {
            skip(lexer);
        }
        if (lexer->lookahead == '/') {
            goto comment;
        }

        if (!saw_newline) {
            switch (lexer->lookahead) {
                case '!':
                    skip(lexer);
                    goto continue_not_is_from_semi;
                case '?':
                    if (valid_symbols[Q_DOT]) {
                        goto q_dot_from_semi;
                    }
                    return false;
                case 'i':
                    return scan_word(lexer, "import");
                case ';':
                    advance(lexer);
                    lexer->mark_end(lexer);
                    return true;
                case 'c':
                    goto context;
                case '}':
                    // noel: the last member of a body on one line.
                    lexer->result_symbol = CLASS_MEMBER_SEMI;
                    return valid_symbols[CLASS_MEMBER_SEMI];
                default:
                    return false;
            }
        }

        switch (lexer->lookahead) {
            // noel: a line can start with `::f`, but not go on with it.
            case ':':
                skip(lexer);
                return lexer->lookahead == ':';
            case ',':
            case '.':
            case '*':
            case '%':
            case '>':
            case '<':
            case '=':
            case '{':
            case '[':
            case '|':
            case '&':
            case '/':
                return false;
            // noel: a line can't start with a binary `+` or `-`, so insert a
            // semicolon before either, but not before `+=`, `-=` or `->`.
            case '+':
                skip(lexer);
                return lexer->lookahead != '=';
            case '-':
                skip(lexer);
                return lexer->lookahead != '=' && lexer->lookahead != '>';
            // Don't insert a semicolon before `!=`, but do insert one before a unary `!`.
            case '!':
                skip(lexer);
                if (lexer->lookahead == 'i' && valid_symbols[NOT_IS]) {
                    skip(lexer);
                    if (lexer->lookahead == 's') {
                        skip(lexer);
                        if (!iswalnum(lexer->lookahead)) {
                            return true;
                        }
                    }
                }
                return lexer->lookahead != '=';
            case '?':
                if (valid_symbols[Q_DOT]) {
                    goto q_dot_from_semi;
                }
                return true;
            case ';':
                advance(lexer);
                lexer->mark_end(lexer);
                return true;
            default:
                break;
        }

        // noel: the modifiers and annotations of a primary constructor or
        // an accessor, whose declaration a semicolon would end, or of
        // another declaration.
        bool saw_modifier = false;
        char word[MAX_WORD_SIZE] = {0};
        for (;;) {
            if (lexer->lookahead == '@') {
                if (!valid_symbols[CONSTRUCTOR] && !valid_symbols[GET] && !valid_symbols[SET]) {
                    return true;
                }
                skip_annotation(lexer);
            } else if (is_word_start(lexer->lookahead)) {
                skip_word(lexer, word);
                if (!one_of(word, MODIFIERS)) {
                    break;
                }
            } else {
                return true;
            }
            saw_modifier = true;
            if (!skip_blanks(lexer)) {
                return true;
            }
        }

        if (strcmp(word, "constructor") == 0) {
            // A primary constructor, unless it's a secondary one or a
            // variable's name.
            while (iswspace(lexer->lookahead)) {
                skip(lexer);
            }
            return !valid_symbols[CONSTRUCTOR] || lexer->lookahead == '.' || lexer->lookahead == '=';
        }
        if (strcmp(word, "get") == 0) {
            if (!valid_symbols[GET] || !is_accessor(lexer, false)) {
                return true;
            }
            lexer->result_symbol = ACCESSOR;
            return valid_symbols[ACCESSOR];
        }
        if (strcmp(word, "set") == 0) {
            if (!valid_symbols[SET] || !is_accessor(lexer, true)) {
                return true;
            }
            lexer->result_symbol = ACCESSOR;
            return valid_symbols[ACCESSOR];
        }
        if (saw_modifier) {
            return true;
        }
        // Ordinarily, we should not insert a semicolon if there is an `else` on the next line,
        // except for when it's a 'when entry', which has a `->` after the `else`.
        if (strcmp(word, "else") == 0) {
            while (iswspace(lexer->lookahead)) {
                skip(lexer);
            }
            if (lexer->lookahead == '-') {
                skip(lexer);
                return lexer->lookahead == '>';
            }
            return false;
        }
        // If `in` was found and this specific external keyword is valid,
        // return a semi since it's being used in a range test
        if (strcmp(word, "in") == 0) {
            return valid_symbols[IN];
        }
        return !one_of(word, (const char *const[]){"instanceof", "by", "as", "where", NULL});
    }

    while (iswspace(lexer->lookahead)) {
        skip(lexer);
    }

    // noel: the `$$` of a multi-dollar string.
    if (valid_symbols[STRING_PREFIX] && !recovering && lexer->lookahead == '$' && scanner->len < MAX_STRINGS) {
        DollarString string = {0, 0};
        while (lexer->lookahead == '$' && string.dollars < UINT8_MAX) {
            advance(lexer);
            string.dollars++;
        }
        lexer->mark_end(lexer);
        if (lexer->lookahead != '"') {
            return false;
        }
        advance(lexer);
        if (lexer->lookahead == '"') {
            advance(lexer);
            string.multiline = lexer->lookahead == '"';
        }
        scanner->strings[scanner->len++] = string;
        lexer->result_symbol = STRING_PREFIX;
        return true;
    }

context:
    // noel: `context` with context parameters after it. Elsewhere it's a
    // name, as in `context(a) { ... }`.
    if ((valid_symbols[CONTEXT] || valid_symbols[TYPE_CONTEXT]) && lexer->lookahead == 'c') {
        for (const char *c = "context"; *c != '\0'; c++) {
            if (lexer->lookahead != *c) {
                return false;
            }
            advance(lexer);
        }
        lexer->mark_end(lexer);
        while (iswspace(lexer->lookahead)) {
            advance(lexer);
        }
        if (lexer->lookahead != '(' || !skip_parens(lexer).closed || !skip_blanks(lexer)) {
            return false;
        }
        if (valid_symbols[CONTEXT] && at_declaration(lexer)) {
            lexer->result_symbol = CONTEXT;
            return true;
        }
        lexer->result_symbol = TYPE_CONTEXT;
        return valid_symbols[TYPE_CONTEXT] && at_function_type(lexer);
    }

    if (valid_symbols[NOT_IS]) {
        if (lexer->lookahead == '!') {
            advance(lexer);
        continue_not_is_from_semi:
            if (lexer->lookahead == 'i') {
                advance(lexer);
                if (lexer->lookahead == 's') {
                    advance(lexer);
                    lexer->result_symbol = NOT_IS;
                    lexer->mark_end(lexer);
                    return !iswalnum(lexer->lookahead);
                }
            }
        }
    }

    if (valid_symbols[IN]) {
        if (lexer->lookahead == 'i') {
            advance(lexer);
            if (lexer->lookahead == 'n') {
                advance(lexer);
                lexer->result_symbol = IN;
                lexer->mark_end(lexer);
                return !iswalnum(lexer->lookahead);
            }
        }
    }

q_dot_from_semi:
    if (valid_symbols[Q_DOT]) {
        while (iswspace(lexer->lookahead)) {
            skip(lexer);
        }
        if (lexer->lookahead == '?') {
            advance(lexer);
            while (iswspace(lexer->lookahead)) {
                skip(lexer);
            }
            if (lexer->lookahead == '.') {
                advance(lexer);
                lexer->result_symbol = Q_DOT;
                lexer->mark_end(lexer);
                return true;
            }
        }
    }

comment:
    if (valid_symbols[DOLLAR]) {
        return false;
    }

    if (lexer->lookahead == '/') {
        advance(lexer);
        if (lexer->lookahead != '*') {
            return false;
        }
        advance(lexer);

        bool after_star = false;
        unsigned nesting_depth = 1;
        for (;;) {
            switch (lexer->lookahead) {
                case '\0':
                    return false;
                case '*':
                    advance(lexer);
                    after_star = true;
                    break;
                case '/':
                    if (after_star) {
                        advance(lexer);
                        after_star = false;
                        nesting_depth--;
                        if (nesting_depth == 0) {
                            lexer->result_symbol = BLOCK_COMMENT;
                            lexer->mark_end(lexer);
                            return true;
                        }
                    } else {
                        advance(lexer);
                        after_star = false;
                        if (lexer->lookahead == '*') {
                            nesting_depth++;
                            advance(lexer);
                        }
                    }
                    break;
                default:
                    advance(lexer);
                    after_star = false;
                    break;
            }
        }
    }

    return false;
}
