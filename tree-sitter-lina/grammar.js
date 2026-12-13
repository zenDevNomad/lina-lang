const PREC = {
  transform: 1,
  lambda: 2,
  nullish: 3,
  or: 4,
  and: 5,
  equality: 6,
  comparison: 7,
  additive: 8,
  multiplicative: 9,
  unary: 10,
  as: 11,
  member: 12
};

// Words that can follow a complete expression, so after `.^` such a word could
// also be read as the operator after the selector. Everywhere else a keyword in
// a name position is lexed as an identifier on its own, because tree-sitter
// only produces a keyword token where one is valid.
const OPERATOR_WORDS = [
  "map",
  "flatMap",
  "filter",
  "some",
  "every",
  "find",
  "takeWhile",
  "dropWhile",
  "distinctBy",
  "mapObject",
  "filterObject",
  "groupBy",
  "orderBy",
  "with",
  "default",
  "to",
  "else"
];

// The keyword tokens of Lina's lexer.
const KEYWORDS = [
  "as", "default", "else", "export", "false", "filter", "flatMap",
  "from", "groupBy", "if", "import", "input", "map", "match",
  "null", "orderBy", "output", "true", "type", "var", "with",
];

// An object key, selector name, object type or pattern field or update path
// segment, which may be a keyword.
function name($) {
  return reserved("names", $.identifier);
}

// The escapes of a string: `\uXXXX` and the single characters Lina reads.
const ESCAPE = /\\([nrtbf\\"'`$\/]|u[0-9A-Fa-f]{4})/;

const SINGLE = quoted("'");
const DOUBLE = quoted('"');

function bareField($, key) {
  return prec.right(
    PREC.transform,
    seq(
      field("key", choice(seq("(", $._expression, ")"), key, $.string)),
      ":",
      field("value", $._update)
    )
  );
}

export default grammar({
  name: "lina",

  extras: ($) => [/[ \t\r\n]/, $.comment],

  word: ($) => $.identifier,

  // Lina's keywords are reserved where an expression or declaration starts;
  // any keyword may be a name (`name($)`) where the spec allows one.
  reserved: {
    global: () => KEYWORDS,
    names: () => [],
  },

  // Lexed by src/scanner.c as Lina's lexer reads them.
  externals: ($) => [
    $.format_spec,
    $._input_format,
    $._separator,
    $._minus_minus,
    $._minus,
    $._directive_lina,
    $._selector_word,
    $._infix_operand,
    $._type_union,
    $._type_intersection,
    $._type_brace,
    $._local_on_line,
    $._is_type,
    $._type_args,
  ],

  conflicts: ($) => [
    [$._operand, $.parameter],
    // `with` and `update` may begin an update of the operand on
    // the right, or the next infix call. The brace decides.
    ...[$._transform, $.transform_expression, $.infix_call_expression, $.metadata_expression].flatMap(
      (rule) => [[rule, $.update_expression], [rule, $.update_cases_expression]]
    ),
    [$.function_type_parameter, $.parenthesized_type],
    [$.primitive_type, $.array_type],
    [$.type_expression, $.generic_type],
    [$._as_type, $.generic_type],
    [$._as_type, $.type_expression],
  ],

  rules: {
    source_file: ($) =>
      choice(
        seq(repeat($.header_item), alias($._separator, "---"), $._expression),
        $._expression,
        // A library module: declarations without a body.
        repeat1($.header_item)
      ),

    comment: () =>
      token(choice(seq("//", /.*/), seq("/*", /[^*]*\*+([^/*][^*]*\*+)*/, "/"))),

    header_item: ($) =>
      choice(
        $.version_directive,
        $.output_directive,
        $.type_declaration,
        $.schema_declaration,
        $.input_declaration,
        $.import_declaration,
        $.namespace_declaration,
        $.annotation_declaration,
        $.variable_declaration
      ),

    version_directive: ($) =>
      seq(alias($._directive_lina, "%lina"), field("version", choice($.number, $.string, $.identifier))),

    output_directive: ($) => seq("output", optional(field("format", $.format_spec))),

    type_declaration: ($) => seq(optional("export"), $._local_type),

    _local_type: ($) =>
      seq(
        "type",
        field("name", $.identifier),
        optional(field("type_parameters", $.type_parameters)),
        "=",
        field("value", $.type_expression)
      ),

    // `<T, U <: Number>` on a type declaration or a lambda.
    type_parameters: ($) => seq("<", commaSep1($.type_parameter), ">"),

    type_parameter: ($) =>
      seq(field("name", $.identifier), optional(seq("<", ":", field("bound", $.type_expression)))),

    schema_declaration: ($) =>
      seq(
        optional("export"),
        "schema",
        field("name", $.identifier),
        choice(
          seq("=", field("value", $.type_expression)),
          seq("from", field("source", $.string))
        ),
        "format",
        optional(field("format", $.format_spec))
      ),

    input_declaration: ($) =>
      seq(
        "input",
        field("name", $.identifier),
        choice(
          seq(
            ":",
            field("value", $.type_expression),
            optional(seq("format", optional(field("format", $.format_spec))))
          ),
          seq("schema", field("schema", choice($.qualified_name, $.identifier))),
          // `input payload application/json`: a format and no type.
          field("format", alias($._input_format, $.format_spec))
        )
      ),

    // `import M from "m"`, `import * from "m"` for every name, or
    // `import { a, b as c } from "m"` for some. With an unquoted path,
    // `import a, b as c from m::n` imports names, and `import m::n` and
    // `import m::n as M` bind the module.
    import_declaration: ($) =>
      choice(
        seq(
          "import",
          field("name", choice($.identifier, "*", $.import_names)),
          "from",
          field("path", choice($.string, $._from_module_path))
        ),
        seq(
          "import",
          choice(
            seq($.import_name, repeat1(seq(",", $.import_name))),
            alias(seq(field("name", $.identifier), "as", field("alias", $.identifier)), $.import_name)
          ),
          "from",
          field("path", $._from_module_path)
        ),
        seq(
          "import",
          field("path", $.module_path),
          optional(seq("as", field("name", $.identifier)))
        )
      ),

    // `lina::core::Strings`
    module_path: ($) => seq($.identifier, repeat1(seq("::", $.identifier))),

    // After `from`, a path may have one segment: `import * from Util` names
    // `Util.lina` in a module root.
    _from_module_path: ($) => choice($.module_path, alias($.identifier, $.module_path)),

    import_names: ($) => seq("{", commaSep1($.import_name), optional(","), "}"),

    import_name: ($) =>
      seq(field("name", $.identifier), optional(seq("as", field("alias", $.identifier)))),

    // `annotation Info(text: String, level: Number = 1)`.
    annotation_declaration: ($) =>
      seq(
        repeat($.annotation),
        "annotation",
        field("name", $.identifier),
        optional(seq("(", optional(commaSep1($.parameter)), ")"))
      ),

    // `ns h http://example.com/html`: an unquoted URI runs to the next
    // whitespace, so its `//` is not a comment.
    namespace_declaration: ($) =>
      seq("ns", field("prefix", $.identifier), field("uri", choice($.string, $.namespace_uri))),

    namespace_uri: () => token(prec(1, /[^\s"]\S*/)),

    variable_declaration: ($) => seq(repeat($.annotation), optional("export"), $._variable),

    _variable: ($) =>
      seq(
        "var",
        field("name", $.identifier),
        optional(seq(":", field("type", $.type_expression))),
        "=",
        field("value", $._expression)
      ),

    // `@TailRec` or `@Since(version = "1.0")` before a `var`.
    annotation: ($) =>
      seq(
        "@",
        field("name", $.identifier),
        optional(
          seq(
            "(",
            optional(seq(commaSep1($.annotation_argument), optional(","))),
            ")"
          )
        )
      ),

    annotation_argument: ($) =>
      seq(optional(seq(field("name", $.identifier), "=")), field("value", $._expression)),

    // Match and if start complete expressions. Transforms take an
    // update as their right operand, and binary operators bind inside
    // the update. Parentheses turn any of them back into an operand.
    _expression: ($) => choice($.if_expression, $.match_expression, $._transform),

    _transform: ($) =>
      choice($.transform_expression, $.infix_call_expression, $.metadata_expression, prec(PREC.transform, $._update)),

    _update: ($) => choice($.update_expression, $.update_cases_expression, $._operator),

    _operator: ($) =>
      choice($.is_expression, $.binary_expression, $._arithmetic),

    // An `is` test ends a comparison. Only a parenthesized test may be
    // followed by an arithmetic operator, as in `(x is T) ++ "!"`.
    _arithmetic: ($) =>
      choice(alias($._arithmetic_binary, $.binary_expression), $.unary_expression, $.as_expression, $._operand),

    // What a call, selector or subscript applies to: an operand, or another
    // of them. `x as T`, `x match {…}` and operators take parentheses first.
    // A lambda is one too: its body extends as far as it can, and a call or
    // selector that cannot continue the body applies to the lambda.
    _operand: ($) =>
      choice(
        $.do_expression,
        $.lambda_expression,
        $.call_expression,
        $.immediate_selector_expression,
        $.immediate_key_value_selector_expression,
        $.descendant_selector_expression,
        $.descendant_multi_selector_expression,
        $.descendant_key_value_selector_expression,
        $.descendant_attribute_selector_expression,
        $.namespace_selector_expression,
        $.attribute_selector_expression,
        $.attributes_selector_expression,
        $.metadata_selector_expression,
        $.dynamic_selector_expression,
        $.dynamic_multi_selector_expression,
        $.dynamic_attribute_selector_expression,
        $.dynamic_key_value_selector_expression,
        $.present_selector_expression,
        $.assert_present_selector_expression,
        $.member_expression,
        $.filter_selector_expression,
        $.subscript_expression,
        $.parenthesized_expression,
        $.array,
        $.object,
        $.qualified_identifier,
        $.identifier,
        $.implicit_parameter,
        $.null,
        $.boolean,
        $.number,
        $.string,
        $.regex,
        $.temporal
      ),

    // `Strings::camelize`, `lina::core::Strings::camelize`
    // `lina::Core::with`: a member may be named by a keyword.
    qualified_identifier: ($) => prec(1, seq($.identifier, repeat1(seq("::", name($))))),

    // `$`, `$$`, `$$$`: the parameters of an implicit lambda.
    implicit_parameter: () => token(choice("$", "$$", "$$$")),

    parenthesized_expression: ($) => seq("(", $._expression, ")"),

    // `do { var x = 1 --- x }`. `do` starts a block only before `{`, so the
    // opening is one token and `do` alone stays a name.
    do_expression: ($) =>
      seq(
        alias(token(seq("do", /[ \t\r\n]*/, "{")), "do {"),
        // Declarations end with `---`, so an object after a declaration
        // (`var a = x as T { format: "…" }`) belongs to it.
        choice(
          seq(repeat1($.local_declaration), alias($._separator, "---")),
          optional(alias($._separator, "---"))
        ),
        field("body", $._expression),
        "}"
      ),

    local_declaration: ($) =>
      choice(
        alias($._local_type, $.type_declaration),
        $.import_declaration,
        $.namespace_declaration,
        alias($._local_variable, $.variable_declaration)
      ),

    _local_variable: ($) => seq(repeat($.annotation), $._variable),

    // `value is Type`, at the level of the comparisons.
    is_expression: ($) =>
      prec.left(PREC.comparison, seq(field("value", $._operator), alias($._is_type, "is"), field("type", $.type_expression))),

    array: ($) => seq("[", optional(seq(commaSep1($._array_item), optional(","))), "]"),

    _array_item: ($) => choice($._expression, $.conditional_item),

    // `[a, (b) if c]`: the item is present only when the condition holds.
    conditional_item: ($) =>
      seq("(", field("value", $._expression), ")", "if", field("condition", $._expression)),

    object: ($) => seq("{", $._object_body),

    // An option or metadata object must open on the same line as the type.
    _type_object: ($) => seq(alias($._type_brace, "{"), $._object_body),

    _object_body: ($) => seq(optional(seq(commaSep1($.object_field), optional(","))), "}"),

    object_field: ($) =>
      choice(
        $._plain_object_field,
        seq("(", $._plain_object_field, ")", "if", field("condition", $._expression)),
        // `{ (other) }` splices the entries of `other` in.
        seq("(", field("spread", $._expression), ")")
      ),

    _plain_object_field: ($) =>
      choice(
        seq(
          field("key", choice(name($), $.string, $.namespaced_key)),
          optional(field("attributes", $.key_attributes)),
          ":",
          field("value", $._expression)
        ),
        seq(
          "(",
          field("dynamic_key", $._expression),
          ")",
          optional(field("attributes", $.key_attributes)),
          ":",
          field("value", $._expression)
        )
      ),

    // `key @(id: 1, (on: true) if c): value`
    key_attributes: ($) => seq("@", "(", optional(seq(commaSep1($.object_field), optional(","))), ")"),

    namespaced_key: ($) => seq(field("prefix", $.identifier), "#", field("local", choice(name($), $.string))),

    namespace_selector_name: ($) =>
      choice(
        seq(field("prefix", $.identifier), "#", $._local_on_line, field("local", choice(name($), $.string))),
        // The name follows `#` directly: `x.# map f` is the namespace selector.
        seq("#", field("local", choice(alias($._immediate_name, $.identifier), alias($._immediate_string, $.string))))
      ),

    lambda_expression: ($) =>
      prec.right(
        PREC.lambda,
        choice(
          seq(
            optional(field("type_parameters", $.type_parameters)),
            "(",
            optional(commaSep1($.parameter)),
            ")",
            optional(seq(":", field("return_type", $.type_expression))),
            "->",
            field("body", $._expression)
          ),
          // `x -> x + 1`: one parameter without parentheses.
          seq(alias($._bare_parameter, $.parameter), "->", field("body", $._expression))
        )
      ),

    // Lower than a name: after `if` in a guard, `x ->` ends the guard.
    _bare_parameter: ($) => prec(-1, field("name", $.identifier)),

    parameter: ($) =>
      seq(
        repeat($.annotation),
        field("name", $.identifier),
        optional(seq(":", field("type", $.type_expression))),
        optional(seq("=", field("default", $._expression)))
      ),

    update_expression: ($) =>
      prec.left(
        PREC.transform,
        prec.dynamic(1, seq(field("object", $._update), "with", "{", commaSep1($.update_field), optional(","), "}"))
      ),

    // `update` with cases: `x update { s at .status if s == "a" -> "b", .n! -> 1 }`.
    update_cases_expression: ($) =>
      prec.left(
        PREC.transform,
        seq(
          field("object", $._update),
          "update",
          "{",
          optional(seq(commaSep1($.update_case), optional(","))),
          "}"
        )
      ),

    update_case: ($) =>
      seq(
        optional(
          seq(
            choice(
              field("binding", $.identifier),
              seq("(", field("binding", $.identifier), ",", field("index", $.identifier), ")")
            ),
            "at"
          )
        ),
        repeat1($.update_step),
        optional("!"),
        optional(seq("if", field("condition", $._expression))),
        "->",
        field("value", $._expression)
      ),

    update_step: ($) =>
      choice(
        seq(".", optional(choice("@", "*")), field("name", choice($.namespace_selector_name, name($), $.string))),
        seq("[", "*", "]"),
        seq("[", "?", field("filter", $._expression), "]"),
        seq("[", field("index", $._expression), "]")
      ),

    update_field: ($) =>
      seq(field("path", $.path), ":", field("value", $._expression)),

    // `x with { a: 1 }` is an update, not a call of `with` on an object.
    path: ($) => prec(1, seq(choice(name($), $.string), repeat(seq(".", choice(name($), $.string))))),

    match_expression: ($) =>
      seq(
        "match",
        "(",
        field("value", $._expression),
        ")",
        "{",
        commaSep1($.match_arm),
        optional(","),
        "}"
      ),

    match_arm: ($) =>
      seq(
        choice(
          field("pattern", $.pattern),
          seq(field("pattern", alias($._binding_pattern, $.pattern)), "matches", field("regex", $._expression)),
          seq("matches", field("regex", $._expression))
        ),
        optional(seq("if", field("guard", $._expression))),
        "->",
        field("body", $._expression)
      ),

    if_expression: ($) =>
      prec.right(
        seq(
          "if",
          "(",
          field("condition", $._expression),
          ")",
          field("consequence", $._expression),
          "else",
          field("alternative", $._expression)
        )
      ),

    transform_expression: ($) =>
      prec(
        PREC.transform,
        seq(
          field("input", $._transform),
          field(
            "operator",
            choice("map", "flatMap", "filter", "some", "every", "find", "takeWhile", "dropWhile", "distinctBy", "mapObject", "filterObject", "groupBy", "orderBy")
          ),
          field("function", choice($._update, $.bare_field))
        )
      ),

    // `xs joinBy ","`: any function called infix, at the transforms' level.
    // Without a `{` after them, `with` and `match` are the functions of
    // those names (`text replace /a/ with "b"`), and `find` before a literal
    // is the function too (`"banana" find "an"`).
    infix_call_expression: ($) =>
      choice(
        prec(
          PREC.transform,
          seq(
            field("left", $._transform),
            field("function", $.identifier),
            $._infix_operand,
            field("right", choice($._update, alias($._infix_field, $.bare_field)))
          )
        ),
        prec(
          PREC.transform,
          seq(
            field("left", $._transform),
            field("function", alias(choice("with", "match"), $.identifier)),
            field("right", choice($._update, $.bare_field))
          )
        ),
        // `x update y` calls a function named `update`; `x update { .a -> 1 }`
        // is an update with cases.
        prec(
          PREC.transform,
          seq(
            field("left", $._transform),
            field("function", alias("update", $.identifier)),
            field("right", choice($._update, $.bare_field))
          )
        ),
        prec(
          PREC.transform + 1,
          seq(
            field("left", $._transform),
            field("function", alias("find", $.identifier)),
            field("right", choice($.string, $.number, $.regex, $.array, $.object, $.boolean, $.null))
          )
        )
      ),

    // `o mapObject ($$): $ + 1`: one field without braces, as an operand.
    bare_field: ($) => bareField($, choice($.identifier, alias(choice(...KEYWORDS), $.identifier))),

    // The parser recognizes an arbitrary identifier as an infix function
    // only if the next token can start an operand.
    _infix_field: ($) =>
      bareField($, choice($.identifier, alias(choice("if", "match", "true", "false", "null"), $.identifier))),

    // `value <~ { class: "x" }`: metadata assignment, at the transforms' level.
    metadata_expression: ($) =>
      prec(
        PREC.transform,
        seq(field("value", $._transform), "<~", field("metadata", $._update))
      ),

    unary_expression: ($) =>
      prec(PREC.unary, seq(field("operator", choice("!", alias($._minus, "-"))), field("argument", $._arithmetic))),

    // `value as Type`: binds tighter than prefix operators and looser than
    // selectors and calls, as in the Rust parser.
    as_expression: ($) =>
      prec.left(
        PREC.as,
        seq(
          field("value", choice($._operand, $.as_expression)),
          "as",
          field("type", alias($._as_type, $.type_expression)),
          optional(field("options", alias($._type_object, $.object)))
        )
      ),

    binary_expression: ($) =>
      choice(
        prec.left(PREC.nullish, seq(choice($._operator, $.update_expression), choice("??", "default"), $._operator)),
        prec.left(PREC.or, seq($._operator, "||", $._operator)),
        prec.left(PREC.and, seq($._operator, "&&", $._operator)),
        prec.left(PREC.equality, seq($._operator, choice("==", "!=", "~="), $._operator)),
        prec.left(PREC.comparison, seq($._operator, choice("<", "<=", ">", ">=", "to"), $._arithmetic))
      ),

    _arithmetic_binary: ($) =>
      choice(
        prec.left(PREC.additive, seq($._arithmetic, choice("++", alias($._minus_minus, "--"), "+", alias($._minus, "-"), ">>", "<<"), $._arithmetic)),
        prec.left(PREC.multiplicative, seq($._arithmetic, choice("*", "/", "%"), $._arithmetic))
      ),

    immediate_selector_expression: ($) =>
      choice(
        prec.left(PREC.member, seq(field("object", $._operand), ".", "*")),
        // `.*@id`: the attribute of every value; `.*@` alone, all of them.
        prec.left(PREC.member, seq(field("object", $._operand), ".", "*", "@")),
        prec.left(
          PREC.member + 1,
          seq(
            field("object", $._operand),
            ".",
            "*",
            "@",
            field("attribute", $._selector_name)
          )
        ),
        prec.left(
          PREC.member + 1,
          seq(field("object", $._operand), ".", "*", field("property", $._selector_name))
        )
      ),

    immediate_key_value_selector_expression: ($) =>
      prec.left(
        PREC.member,
        seq(
          field("object", $._operand),
          ".",
          "&",
          field("property", choice($.namespace_selector_name, name($), $.string))
        )
      ),

    descendant_selector_expression: ($) =>
      prec.left(
        PREC.member,
        choice(
          seq(
            field("object", $._operand),
            "..",
            field("property", choice($.namespace_selector_name, alias($._adjacent_default_namespace_name, $.namespace_selector_name), name($), $.string))
          ),
          seq(field("object", $._operand), "..", "*")
        )
      ),

    // `..*name`: every value with the name, at any depth.
    descendant_multi_selector_expression: ($) =>
      prec.left(
        PREC.member + 1,
        seq(
          field("object", $._operand),
          "..",
          "*",
          field("property", choice($.namespace_selector_name, name($), $.string))
        )
      ),

    // `..@id`, `..^class`, `..#`: the selector on every descendant.
    descendant_attribute_selector_expression: ($) =>
      choice(
        prec.left(PREC.member, seq(field("object", $._operand), "..", token.immediate("@"))),
        prec.left(
          PREC.member + 1,
          seq(field("object", $._operand), "..", token.immediate("@"), field("property", $._selector_name))
        ),
        prec.left(PREC.member, seq(field("object", $._operand), "..", token.immediate("#"))),
        prec.left(PREC.member, seq(field("object", $._operand), "..", token.immediate("^"))),
        prec.left(
          PREC.member + 1,
          seq(
            field("object", $._operand),
            "..",
            token.immediate("^"),
            field("name", choice(alias($._immediate_name, $.identifier), alias($._immediate_string, $.string)))
          )
        )
      ),

    // `.#`: the namespace of the value's key.
    namespace_selector_expression: ($) =>
      prec.left(PREC.member, seq(field("object", $._operand), field("operator", choice(".", "?.")), "#")),

    descendant_key_value_selector_expression: ($) =>
      prec.left(
        PREC.member,
        seq(
          field("object", $._operand),
          "..",
          token.immediate("&"),
          field("property", choice($.namespace_selector_name, name($), $.string))
        )
      ),

    attribute_selector_expression: ($) =>
      prec.left(
        PREC.member + 1,
        seq(
          field("object", $._operand),
          field("operator", choice(".", "?.")),
          "@",
          field("property", $._selector_name)
        )
      ),

    // `value.^` and `value.^name`. A name must follow `^` directly, so in
    // `x.^ map f` the word is the operator, as in the Rust parser.
    metadata_selector_expression: ($) =>
      choice(
        prec.left(PREC.member, seq(field("object", $._operand), ".", "^")),
        prec.left(
          PREC.member + 1,
          seq(
            field("object", $._operand),
            ".",
            "^",
            field(
              "name",
              choice(
                alias($._immediate_name, $.identifier),
                alias($._immediate_operator_word, $.identifier),
                alias($._immediate_string, $.string)
              )
            )
          )
        )
      ),

    _immediate_name: () => token.immediate(prec(1, /[A-Za-z_][A-Za-z0-9_]*/)),

    // `x.^map`: tree-sitter lexes these words as keywords before any name.
    _immediate_operator_word: () => token.immediate(prec(2, choice(...OPERATOR_WORDS, "as", "if"))),

    // A selector like `x.*"line-id"` needs the quote next to the operator.
    _immediate_string: ($) =>
      choice(
        token.immediate(prec(1, choice(SINGLE.literal, DOUBLE.literal))),
        seq($._backtick, $._template_body),
        seq($._immediate_single_head, $._single_interpolation),
        seq($._immediate_double_head, $._double_interpolation)
      ),

    _immediate_single_head: () => token.immediate(prec(1, SINGLE.head)),
    _immediate_double_head: () => token.immediate(prec(1, DOUBLE.head)),

    // The name after `.*`, `.@` or `..@`, which is optional. A word directly
    // after them is the name, even a keyword (`x.@as`); a word after a space
    // or a line break starts the operator after the selector (`x.* filter
    // $ > 1`), as in the Rust parser. src/scanner.c lexes the word.
    _selector_name: ($) =>
      choice(
        alias($._adjacent_namespace_name, $.namespace_selector_name),
        alias($._selector_word, $.identifier),
        alias($._immediate_string, $.string)
      ),

    // The prefix must be adjacent too. A regular identifier here shifts
    // `joinBy` in `x.* joinBy ","` into an unfinished namespace name.
    _adjacent_default_namespace_name: ($) =>
      seq(
        token.immediate("#"),
        field("local", choice(alias($._immediate_name, $.identifier), alias($._immediate_string, $.string)))
      ),

    _adjacent_namespace_name: ($) =>
      seq(
        choice(seq(field("prefix", alias($._immediate_name, $.identifier)), "#"), token.immediate("#")),
        $._local_on_line,
        field("local", choice(name($), $.string))
      ),

    attributes_selector_expression: ($) =>
      prec.left(
        PREC.member,
        seq(field("object", $._operand), field("operator", choice(".", "?.")), "@")
      ),

    dynamic_selector_expression: ($) =>
      prec.left(
        PREC.member,
        seq(field("object", $._operand), "[", "(", field("selector", $._expression), ")", "]")
      ),

    dynamic_multi_selector_expression: ($) =>
      prec.left(
        PREC.member,
        seq(field("object", $._operand), "[", "*", "(", field("selector", $._expression), ")", "]")
      ),

    dynamic_attribute_selector_expression: ($) =>
      prec.left(
        PREC.member,
        seq(field("object", $._operand), "[", "@", "(", field("selector", $._expression), ")", "]")
      ),

    dynamic_key_value_selector_expression: ($) =>
      prec.left(
        PREC.member,
        seq(field("object", $._operand), "[", "&", "(", field("selector", $._expression), ")", "]")
      ),

    present_selector_expression: ($) =>
      prec.left(PREC.member + 1, seq(field("object", $._operand), "?")),

    assert_present_selector_expression: ($) =>
      prec.left(PREC.member + 1, seq(field("object", $._operand), "!")),

    filter_selector_expression: ($) =>
      prec.left(
        PREC.member,
        seq(field("object", $._operand), "[", "?", field("predicate", $._expression), "]")
      ),

    member_expression: ($) =>
      prec.left(
        PREC.member,
        seq(
          field("object", $._operand),
          field("operator", choice(".", "?.")),
          field("property", choice($.namespace_selector_name, name($), $.string))
        )
      ),

    subscript_expression: ($) =>
      prec.left(
        PREC.member,
        seq(
          field("object", $._operand),
          "[",
          // `[a to b]`: the index is a range expression.
          field("index", $._expression),
          "]"
        )
      ),

    call_expression: ($) =>
      prec.left(
        PREC.member,
        seq(
          field(
            "function",
            choice(
              $._operand,
              // Where an expression starts, `map(xs, f)` calls the function.
              alias(choice("map", "flatMap", "filter", "groupBy", "orderBy"), $.identifier)
            )
          ),
          "(",
          optional(commaSep1($._expression)),
          ")"
        )
      ),

    type_expression: ($) =>
      choice(
        $.function_type,
        $.union_type,
        $.intersection_type,
        $.array_type,
        $.generic_type,
        $.object_type,
        $.parenthesized_type,
        $.type_selector,
        $.type_metadata,
        $.literal_type,
        $.primitive_type,
        $.qualified_name,
        $.module_path,
        $.identifier
      ),

    // The type of `as`: braces after it are the coercion options, never
    // metadata (`x as Number { format: "#.00" }`), so neither it nor a
    // selector on it ends in metadata.
    _as_type: ($) =>
      choice(
        $.function_type,
        $.union_type,
        $.intersection_type,
        $.array_type,
        $.generic_type,
        $.object_type,
        $.parenthesized_type,
        alias($._as_type_selector, $.type_selector),
        $.literal_type,
        $.primitive_type,
        $.qualified_name,
        $.module_path,
        $.identifier
      ),

    _as_type_selector: ($) =>
      prec.left(
        3,
        seq(
          field("type", alias($._as_type, $.type_expression)),
          ".",
          field("field", choice(name($), $.string))
        )
      ),

    parenthesized_type: ($) => seq("(", $.type_expression, ")"),

    function_type: ($) =>
      prec.right(
        seq(
          "(",
          optional(seq(commaSep1($.function_type_parameter), optional(","))),
          ")",
          "->",
          field("result", $.type_expression)
        )
      ),

    // `String`, `name: String` or `name?: String`.
    function_type_parameter: ($) =>
      choice(
        $.type_expression,
        seq(field("name", name($)), optional("?"), ":", field("type", $.type_expression))
      ),

    union_type: ($) => prec.left(1, seq($.type_expression, alias($._type_union, "|"), $.type_expression)),

    intersection_type: ($) => prec.left(2, seq($.type_expression, alias($._type_intersection, "&"), $.type_expression)),

    array_type: ($) => seq("Array", choice("<", alias($._type_args, "<")), $.type_expression, ">"),

    // `Type<String>`, `Box<Number>`, `util.Pair<A, B>`.
    generic_type: ($) =>
      seq(
        field("name", choice($.identifier, $.qualified_name)),
        choice("<", alias($._type_args, "<")),
        commaSep1($.type_expression),
        ">"
      ),

    // `Box<Number>.value`, `T."a b"`; `T.a` is a qualified name.
    type_selector: ($) =>
      prec.left(
        3,
        seq(field("type", $.type_expression), ".", field("field", choice(name($), $.string)))
      ),

    // `Number { format: "#.00" }`
    type_metadata: ($) => prec.left(3, seq(field("type", $.type_expression), field("metadata", alias($._type_object, $.object)))),

    // `{ }`, closed `{| |}`, ordered `{- -}`, closed and ordered `{-| |-}`.
    object_type: ($) =>
      choice(
        seq("{", optional($._object_type_fields), "}"),
        seq("{|", optional($._object_type_fields), "|}"),
        seq("{-", optional($._object_type_fields), "-}"),
        seq("{-|", optional($._object_type_fields), "|-}"),
        "{||}",
        "{--}",
        "{-||-}"
      ),

    _object_type_fields: ($) => seq(commaSep1($.object_type_field), optional(",")),

    object_type_field: ($) =>
      seq(
        field(
          "name",
          choice(name($), $.string, $.namespaced_key, seq("(", field("key_type", $.type_expression), ")"))
        ),
        optional("*"),
        optional("?"),
        optional(seq("@", "(", optional(seq(commaSep1($.object_type_field), optional(","))), ")")),
        ":",
        field("type", $.type_expression)
      ),

    primitive_type: () =>
      choice("Any", "Null", "Boolean", "Number", "String", "Date", "Time", "DateTime", "Array"),

    literal_type: ($) => choice($.boolean, $.number, $.string, seq(alias($._minus, "-"), $.number)),

    _binding_pattern: ($) => $.identifier,

    pattern: ($) =>
      choice(
        "_",
        // `matches -> …` binds a name `matches`; `matches re -> …` is a regex
        // arm.
        prec(1, alias("matches", $.identifier)),
        $.null,
        $.boolean,
        $.number,
        $.string,
        $.identifier,
        $.bound_pattern,
        $.array_pattern,
        $.object_pattern,
        $.function_type,
        // `Number | String`, `Array<Number>`: type patterns.
        $.union_type_pattern,
        $.generic_type
      ),

    union_type_pattern: ($) =>
      seq($._type_pattern_member, repeat1(seq("|", $._type_pattern_member))),

    _type_pattern_member: ($) =>
      choice($.identifier, $.generic_type, $.qualified_name),

    // `s: String`, `x: "a"`: a pattern that also binds the value.
    bound_pattern: ($) => seq(field("name", $.identifier), ":", field("pattern", $.pattern)),

    // `[head, ...tail]` names the first item and the rest.
    array_pattern: ($) =>
      seq(
        "[",
        optional(seq(commaSep1($.pattern), optional(seq(",", $.rest_pattern)))),
        optional(","),
        "]"
      ),

    // `{(key): value, ...rest}` names the first key, its value and the rest.
    object_pattern: ($) =>
      seq(
        "{",
        optional(
          choice(
            seq(commaSep1($.object_pattern_field), optional(",")),
            seq($.key_value_pattern, ",", $.rest_pattern, optional(","))
          )
        ),
        "}"
      ),

    key_value_pattern: ($) =>
      seq("(", field("key", choice($.identifier, "_")), ")", ":", field("value", choice($.identifier, "_"))),

    rest_pattern: ($) => seq("...", field("name", choice($.identifier, "_"))),

    object_pattern_field: ($) =>
      seq(field("name", choice(name($), $.string)), optional(seq(":", field("pattern", $.pattern)))),

    qualified_name: ($) => prec(1, seq($.identifier, repeat1(seq(".", $.identifier)))),

    null: () => "null",
    boolean: () => choice("true", "false"),
    number: () => token(/[0-9]+(\.[0-9]+)?([eE][+-]?[0-9]+)?/),
    // `/[0-9]+/`, where an operand starts; only `\/` is an escape.
    // A slash immediately following a backslash belongs to the pattern.
    // Group a run of backslashes with the next character, even for `\\/`.
    regex: () =>
      token(seq("/", choice(/[^\/\\*\r\n]/, /\\+[^\\\r\n]/), repeat(choice(/[^\/\\\r\n]/, /\\+[^\\\r\n]/)), "/")),
    // `|2024-01-15|`, `|10:30:00Z|`, `|P1D|`, `|+02:00|`, where an operand
    // starts.
    temporal: () => token(seq("|", /[0-9PZ+\-][^|\r\n]*/, "|")),

    // Balance interpolations in the grammar. Keeping the pieces hidden
    // gives editor queries a single string node at any nesting depth.
    string: ($) =>
      choice(
        token(SINGLE.literal),
        token(DOUBLE.literal),
        seq($._template_start, $._template_body),
        seq($._single_head, $._single_interpolation),
        seq($._double_head, $._double_interpolation)
      ),

    _single_head: () => token(SINGLE.head),
    _double_head: () => token(DOUBLE.head),
    _single_interpolation: ($) => interpolation($, $._single_middle, $._single_tail),
    _double_interpolation: ($) => interpolation($, $._double_middle, $._double_tail),
    _single_middle: () => token.immediate(SINGLE.middle),
    _double_middle: () => token.immediate(DOUBLE.middle),
    _single_tail: () => token.immediate(SINGLE.tail),
    _double_tail: () => token.immediate(DOUBLE.tail),

    _template_start: () => /`/,
    _backtick: () => token.immediate(/`/),
    _template_body: ($) =>
      seq(
        repeat(
          choice(
            $._template_text,
            seq($._dollar_paren, repeat($._paren_item), $._close_paren),
            seq($._dollar_brace, repeat($._brace_item), $._close_brace)
          )
        ),
        $._backtick
      ),

    // Give text precedence over comments. In a template, even a line
    // that starts with `//` is part of the literal.
    _template_text: () => token.immediate(prec(1, choice(/[^`\\$]+/, ESCAPE, "$"))),
    _dollar_paren: () => token.immediate(prec(1, /\$\(/)),
    _dollar_brace: () => token.immediate(prec(1, /\$\{/)),

    _paren_item: ($) =>
      choice($._paren_text, $._immediate_string, seq($._open_paren, repeat($._paren_item), $._close_paren)),
    _open_paren: () => token.immediate(/\(/),
    _close_paren: () => token.immediate(/\)/),
    _paren_text: () => token.immediate(prec(1, /[^()"'`]+/)),

    _brace_item: ($) =>
      choice($._brace_text, $._immediate_string, seq($._open_brace, repeat($._brace_item), $._close_brace)),
    _open_brace: () => token.immediate(/\{/),
    _close_brace: () => token.immediate(/\}/),
    _brace_text: () => token.immediate(prec(1, /[^{}"'`]+/)),

    identifier: () => /[A-Za-z_][A-Za-z0-9_]*/,
  }
});

// Each string segment includes its delimiters. There is no gap where
// Tree-sitter could skip spaces, newlines or comments as extras.
function quoted(quote) {
  const ordinary = new RegExp(String.raw`[^${quote}\\\r\n$]`);
  // A run of dollar signs ends the segment if the next character is `(`.
  const afterDollar = new RegExp(String.raw`[^${quote}\\\r\n$(]`);
  const text = seq(
    repeat(choice(ordinary, ESCAPE, seq(/\$+/, choice(afterDollar, ESCAPE)))),
    optional(/\$+/)
  );
  return {
    literal: seq(quote, text, quote),
    head: seq(quote, text, "$("),
    middle: seq(")", text, "$("),
    tail: seq(")", text, quote),
  };
}

function interpolation($, middle, tail) {
  return seq(repeat($._paren_item), repeat(seq(middle, repeat($._paren_item))), tail);
}

function commaSep1(rule) {
  return seq(rule, repeat(seq(",", rule)));
}
