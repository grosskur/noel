// noel: the end of a line in go.work. Go accepts the end of the file in
// place of the last line's newline, which a grammar alone can't see.

#include "tree_sitter/parser.h"

enum TokenType {
  NEWLINE,
};

void *tree_sitter_gowork_external_scanner_create(void) { return NULL; }

void tree_sitter_gowork_external_scanner_destroy(void *payload) {}

unsigned tree_sitter_gowork_external_scanner_serialize(void *payload,
                                                       char *buffer) {
  return 0;
}

void tree_sitter_gowork_external_scanner_deserialize(void *payload,
                                                     const char *buffer,
                                                     unsigned length) {}

// A newline (after any spaces, tabs or carriage return), or the end of the
// file.
bool tree_sitter_gowork_external_scanner_scan(void *payload, TSLexer *lexer,
                                              const bool *valid_symbols) {
  if (!valid_symbols[NEWLINE]) {
    return false;
  }
  while (lexer->lookahead == ' ' || lexer->lookahead == '\t' ||
         lexer->lookahead == '\r') {
    lexer->advance(lexer, true);
  }
  if (lexer->lookahead == '\n') {
    lexer->advance(lexer, false);
    lexer->result_symbol = NEWLINE;
    return true;
  }
  if (lexer->eof(lexer)) {
    lexer->result_symbol = NEWLINE;
    return true;
  }
  return false;
}
