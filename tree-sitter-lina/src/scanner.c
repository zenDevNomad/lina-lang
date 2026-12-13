// The tokens that Lina's lexer reads differently from tree-sitter's
// context-aware lexer.
//
// Lina's lexer takes the longest match whatever may follow: `---` is always
// the header separator, never `--` and `-`, `--` is never two `-`, and
// `%lina` is always the version directive, never `%` and a name. The
// format text of `output`, `input` and `schema` runs to the end of the line
// or to `---`, whichever comes first, and a `---` inside a quoted property
// value does not end it. A word directly after `.*` or `.@` names the
// selector, even a keyword; after a space or a line break it starts the next
// operator.

#include "tree_sitter/parser.h"

#include <stdbool.h>
#include <stdint.h>
#include <string.h>

enum TokenType {
  FORMAT_SPEC,
  INPUT_FORMAT,
  SEPARATOR,
  MINUS_MINUS,
  MINUS,
  DIRECTIVE_LINA,
  SELECTOR_WORD,
  INFIX_OPERAND,
  TYPE_UNION,
  TYPE_INTERSECTION,
  TYPE_BRACE,
  LOCAL_ON_LINE,
  IS_TYPE,
  TYPE_ARGS,
};

void *tree_sitter_lina_external_scanner_create(void) { return NULL; }

void tree_sitter_lina_external_scanner_destroy(void *payload) { (void)payload; }

unsigned tree_sitter_lina_external_scanner_serialize(void *payload, char *buffer) {
  (void)payload;
  (void)buffer;
  return 0;
}

void tree_sitter_lina_external_scanner_deserialize(void *payload, const char *buffer,
                                                   unsigned length) {
  (void)payload;
  (void)buffer;
  (void)length;
}

static bool is_line_end(TSLexer *lexer) {
  return lexer->eof(lexer) || lexer->lookahead == '\n' || lexer->lookahead == '\r';
}

static bool is_word_char(int32_t c) {
  return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '_';
}

enum Format { FORMAT_FOUND, FORMAT_NONE, FORMAT_REJECTED };

// The format text after `output`, `format` or an input's name: the rest of
// the line up to `---` or a comment, without the spaces at its end. An
// input's format starts with a name other than `schema`. A `---` where the
// format would start is the separator.
static enum Format scan_format(TSLexer *lexer, bool input) {
  while (lexer->lookahead == ' ' || lexer->lookahead == '\t') {
    lexer->advance(lexer, true);
  }
  if (is_line_end(lexer)) {
    return FORMAT_NONE;
  }
  bool found = false;
  if (input) {
    if (!is_word_char(lexer->lookahead) || (lexer->lookahead >= '0' && lexer->lookahead <= '9')) {
      return FORMAT_REJECTED;
    }
    static const char schema[] = "schema";
    unsigned matched = 0;
    while (is_word_char(lexer->lookahead)) {
      if (matched < sizeof schema - 1 && lexer->lookahead == schema[matched]) {
        matched++;
      } else {
        matched = sizeof schema;
      }
      lexer->advance(lexer, false);
    }
    if (matched == sizeof schema - 1) {
      return FORMAT_REJECTED;
    }
    found = true;
    lexer->mark_end(lexer);
  }
  while (!is_line_end(lexer)) {
    int32_t c = lexer->lookahead;
    if (c == ';' || c == '\\' || c == 0xFEFF) {
      break;
    }
    if (c == '"' || c == '\'' || c == '`') {
      lexer->advance(lexer, false);
      while (!is_line_end(lexer) && lexer->lookahead != c) {
        if (lexer->lookahead == '\\') {
          lexer->advance(lexer, false);
          if (is_line_end(lexer)) {
            break;
          }
        }
        lexer->advance(lexer, false);
      }
      if (lexer->lookahead == c) {
        lexer->advance(lexer, false);
      }
    } else if (c == '-') {
      unsigned dashes = 0;
      while (lexer->lookahead == '-' && dashes < 3) {
        lexer->advance(lexer, false);
        dashes++;
      }
      if (dashes == 3) {
        if (!found) {
          lexer->mark_end(lexer);
          lexer->result_symbol = SEPARATOR;
          return FORMAT_FOUND;
        }
        break;
      }
    } else if (c == '/') {
      lexer->advance(lexer, false);
      if (lexer->lookahead == '/' || lexer->lookahead == '*') {
        if (!found) {
          return FORMAT_REJECTED;
        }
        break;
      }
    } else {
      lexer->advance(lexer, false);
      if (c == ' ' || c == '\t') {
        continue;
      }
    }
    found = true;
    lexer->mark_end(lexer);
  }
  lexer->result_symbol = input ? INPUT_FORMAT : FORMAT_SPEC;
  return found ? FORMAT_FOUND : FORMAT_REJECTED;
}

static bool is_word_start(int32_t c) {
  return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || c == '_';
}

// A word directly after `.*` or `.@`, unless `#` follows it: `ns#name` is the
// grammar's.
static bool scan_selector_word(TSLexer *lexer) {
  if (!is_word_start(lexer->lookahead)) {
    return false;
  }
  while (is_word_char(lexer->lookahead)) {
    lexer->advance(lexer, false);
  }
  lexer->mark_end(lexer);
  while (lexer->lookahead == ' ' || lexer->lookahead == '\t') {
    lexer->advance(lexer, false);
  }
  if (lexer->lookahead == '#') {
    return false;
  }
  lexer->result_symbol = SELECTOR_WORD;
  return true;
}

// Lookahead only: leave comments in the tree. mark_end was called
// before this, so none of the skipped text will enter the token.
static bool skip_trivia(TSLexer *lexer) {
  for (;;) {
    while (lexer->lookahead == ' ' || lexer->lookahead == '\t' ||
           lexer->lookahead == '\r' || lexer->lookahead == '\n') {
      lexer->advance(lexer, false);
    }
    if (lexer->lookahead != '/') {
      return true;
    }
    lexer->advance(lexer, false);
    if (lexer->lookahead == '/') {
      while (!is_line_end(lexer)) {
        lexer->advance(lexer, false);
      }
    } else if (lexer->lookahead == '*') {
      lexer->advance(lexer, false);
      bool star = false;
      while (!lexer->eof(lexer)) {
        int32_t c = lexer->lookahead;
        lexer->advance(lexer, false);
        if (star && c == '/') {
          break;
        }
        star = c == '*';
      }
    } else {
      return false;
    }
  }
}

// Only short words can be keywords. Consume the entire word, keeping
// enough characters to distinguish all the keywords looked up below.
static void read_word(TSLexer *lexer, char word[9]) {
  unsigned len = 0;
  while (is_word_char(lexer->lookahead)) {
    if (len < 8) {
      word[len++] = (char)lexer->lookahead;
    }
    lexer->advance(lexer, false);
  }
  word[len] = '\0';
}

// Unlike `map(xs, f)` at expression start, `xs f map(...)` cannot use
// a transform keyword to start the operand (Parser::infix_call_follows).
static bool scan_infix_operand(TSLexer *lexer) {
  lexer->mark_end(lexer);
  lexer->result_symbol = INFIX_OPERAND;
  if (!skip_trivia(lexer)) {
    return true;  // A regex literal.
  }
  char word[9];
  read_word(lexer, word);
  return strcmp(word, "map") && strcmp(word, "flatMap") && strcmp(word, "filter") &&
         strcmp(word, "groupBy") && strcmp(word, "orderBy");
}

// `x is name` can be an infix call. A literal or type, including
// `mod.Type` and `lina::core::Mod::Type`, makes `is` a type test.
static bool scan_is_type(TSLexer *lexer) {
  lexer->advance(lexer, false);  // i
  if (lexer->lookahead != 's') {
    return false;
  }
  lexer->advance(lexer, false);
  if (is_word_char(lexer->lookahead)) {
    return false;
  }
  lexer->mark_end(lexer);
  lexer->result_symbol = IS_TYPE;
  if (!skip_trivia(lexer)) {
    return false;
  }
  if (!is_word_start(lexer->lookahead)) {
    int32_t c = lexer->lookahead;
    if (c == '-') {
      lexer->advance(lexer, false);
      c = lexer->lookahead;
      return c >= '0' && c <= '9';
    }
    return c == '(' || c == '{' || c == '"' || c == '\'' || c == '`' ||
           (c >= '0' && c <= '9');
  }
  char word[9];
  read_word(lexer, word);
  if ((word[0] >= 'A' && word[0] <= 'Z') || !strcmp(word, "true") ||
      !strcmp(word, "false") || !strcmp(word, "null")) {
    return true;
  }
  skip_trivia(lexer);
  if (lexer->lookahead == '.') {
    lexer->advance(lexer, false);
    skip_trivia(lexer);
    return lexer->lookahead >= 'A' && lexer->lookahead <= 'Z';
  }
  while (lexer->lookahead == ':') {
    lexer->advance(lexer, false);
    if (lexer->lookahead != ':') {
      break;
    }
    lexer->advance(lexer, false);
    skip_trivia(lexer);
    read_word(lexer, word);
    skip_trivia(lexer);
  }
  return word[0] >= 'A' && word[0] <= 'Z';
}

// After `is T` the sequence `<Name>` is a type argument, even when
// the following expression would also fit a chain of comparisons.
// Other type arguments are unambiguous and stay with the grammar.
static bool scan_type_args(TSLexer *lexer) {
  lexer->advance(lexer, false);
  lexer->mark_end(lexer);
  lexer->result_symbol = TYPE_ARGS;
  if (!skip_trivia(lexer) || !is_word_start(lexer->lookahead)) {
    return false;
  }
  while (is_word_char(lexer->lookahead)) {
    lexer->advance(lexer, false);
  }
  return skip_trivia(lexer) && lexer->lookahead == '>';
}

bool tree_sitter_lina_external_scanner_scan(void *payload, TSLexer *lexer,
                                            const bool *valid_symbols) {
  (void)payload;
  bool recovering = valid_symbols[FORMAT_SPEC] && valid_symbols[INPUT_FORMAT];
  if (!recovering && (valid_symbols[FORMAT_SPEC] || valid_symbols[INPUT_FORMAT])) {
    switch (scan_format(lexer, valid_symbols[INPUT_FORMAT])) {
      case FORMAT_FOUND:
        return true;
      case FORMAT_REJECTED:
        return false;
      case FORMAT_NONE:
        break;
    }
  }
  if (!recovering && valid_symbols[LOCAL_ON_LINE]) {
    while (lexer->lookahead == ' ' || lexer->lookahead == '\t') {
      lexer->advance(lexer, true);
    }
    lexer->result_symbol = LOCAL_ON_LINE;
    return !is_line_end(lexer);
  }
  if (!recovering && valid_symbols[INFIX_OPERAND]) {
    return scan_infix_operand(lexer);
  }
  if (!recovering && valid_symbols[SELECTOR_WORD]) {
    if (scan_selector_word(lexer)) {
      return true;
    }
    if (is_word_start(lexer->lookahead)) {
      return false;
    }
  }
  // The token after a type may start a continuation only on the
  // same line. Leave `|}`, `|-}`, `||` and `&&` to the grammar.
  if (!recovering &&
      (valid_symbols[TYPE_UNION] || valid_symbols[TYPE_INTERSECTION] ||
       valid_symbols[TYPE_BRACE] || valid_symbols[TYPE_ARGS])) {
    while (lexer->lookahead == ' ' || lexer->lookahead == '\t') {
      lexer->advance(lexer, true);
    }
    if (valid_symbols[TYPE_ARGS] && lexer->lookahead == '<') {
      return scan_type_args(lexer);
    }
    if (valid_symbols[TYPE_BRACE] && lexer->lookahead == '{') {
      lexer->advance(lexer, false);
      lexer->result_symbol = TYPE_BRACE;
      return true;
    }
    if (valid_symbols[TYPE_UNION] && lexer->lookahead == '|') {
      lexer->advance(lexer, false);
      lexer->mark_end(lexer);
      lexer->result_symbol = TYPE_UNION;
      if (lexer->lookahead == '-') {
        lexer->advance(lexer, false);
        return lexer->lookahead != '}';
      }
      return lexer->lookahead != '|' && lexer->lookahead != '}';
    }
    if (valid_symbols[TYPE_INTERSECTION] && lexer->lookahead == '&') {
      lexer->advance(lexer, false);
      lexer->mark_end(lexer);
      lexer->result_symbol = TYPE_INTERSECTION;
      return lexer->lookahead != '&';
    }
  }
  while (lexer->lookahead == ' ' || lexer->lookahead == '\t' || lexer->lookahead == '\r' ||
         lexer->lookahead == '\n') {
    lexer->advance(lexer, true);
  }
  if (!recovering && valid_symbols[IS_TYPE] && lexer->lookahead == 'i') {
    return scan_is_type(lexer);
  }
  if (lexer->lookahead == '%') {
    lexer->advance(lexer, false);
    for (const char *rest = "lina"; *rest; rest++) {
      if (lexer->lookahead != *rest) {
        return false;
      }
      lexer->advance(lexer, false);
    }
    if (is_word_char(lexer->lookahead)) {
      return false;
    }
    lexer->result_symbol = DIRECTIVE_LINA;
    return true;
  }
  if (lexer->lookahead != '-') {
    return false;
  }
  lexer->advance(lexer, false);
  // `->` and the `-}` that closes an exact object type are the grammar's.
  if (lexer->lookahead == '>' || lexer->lookahead == '}') {
    return false;
  }
  if (lexer->lookahead != '-') {
    lexer->result_symbol = MINUS;
    return true;
  }
  lexer->advance(lexer, false);
  if (lexer->lookahead != '-') {
    lexer->result_symbol = MINUS_MINUS;
    return true;
  }
  lexer->advance(lexer, false);
  lexer->result_symbol = SEPARATOR;
  return true;
}
