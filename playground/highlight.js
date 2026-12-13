// Syntax highlighting for the playground's Monaco editor: Monarch
// tokenizer for Lina. Plain data and a function, so Node can test it
// without Monaco (see highlight.test.mjs).

const shared = {
  operators: [
    "=", "==", "!=", "~=", "<", ">", "<=", ">=", "+", "-", "*", "/", "++", "--",
    "->", "<~", ">>", "<<", "!", "?", ":", "::", "..", ".^", ".@", ".*", ".#", "@",
  ],
  symbols: /[=><!~?:&|+\-*\/^%@.#]+/,
  escapes: /\\(?:[btnfr"'`\\$\/]|u[0-9A-Fa-f]{4})/,
};

/** Lina (`.lina`, `%lina 0.1`). */
export const lina = {
  ...shared,
  defaultToken: "",
  keywords: [
    "var", "type", "schema", "import", "from", "export", "input", "output", "if", "else",
    "match", "matches", "with", "update", "at", "as", "is", "default", "to", "true", "false",
    "null", "format", "ns",
  ],
  typeKeywords: [
    "String", "Number", "Boolean", "Object", "Array", "Date", "DateTime", "LocalDateTime",
    "LocalTime", "Time", "TimeZone", "Period", "Binary", "Null", "Any", "Nothing", "Key",
    "Regex", "Range", "Uri", "Type", "Namespace",
  ],
  tokenizer: {
    root: [
      [/^%lina\s+[0-9.]+/, "keyword.directive"],
      [/^---\s*$/, "keyword.separator"],
      [/\b(output|input)(\s+)([a-z]+\/[\w.+\-]+)/, ["keyword", "", "type.mime"]],
      [/\|[^|\n]*\|/, "number.date"],
      [/[a-zA-Z_$][\w$]*/, {
        cases: { "@keywords": "keyword", "@typeKeywords": "type", "@default": "identifier" },
      }],
      { include: "@whitespace" },
      [/[{}()\[\]]/, "@brackets"],
      [/@symbols/, { cases: { "@operators": "operator", "@default": "" } }],
      [/\d+(\.\d+)?([eE][+-]?\d+)?/, "number"],
      [/"/, "string", "@string_double"],
      [/'/, "string", "@string_single"],
      [/`/, "string", "@string_back"],
      [/[;,]/, "delimiter"],
    ],
    whitespace: [
      [/[ \t\r\n]+/, ""],
      [/\/\*/, "comment", "@comment"],
      [/\/\/.*$/, "comment"],
    ],
    comment: [
      [/[^/*]+/, "comment"],
      [/\*\//, "comment", "@pop"],
      [/[/*]/, "comment"],
    ],
    string_double: [
      [/\$\(/, { token: "delimiter.interpolation", next: "@interpolation" }],
      [/\$[a-zA-Z_$][\w]*/, "variable"],
      [/[^\\"$]+/, "string"],
      [/@escapes/, "string.escape"],
      [/\\./, "string.escape.invalid"],
      [/\$/, "string"],
      [/"/, "string", "@pop"],
    ],
    string_single: [
      [/[^\\']+/, "string"],
      [/@escapes/, "string.escape"],
      [/\\./, "string.escape.invalid"],
      [/'/, "string", "@pop"],
    ],
    // Strings interpolate with `$(…)` and `$name`; backtick strings also
    // with `${…}`.
    string_back: [
      [/\$\{/, { token: "delimiter.interpolation", next: "@template" }],
      [/\$\(/, { token: "delimiter.interpolation", next: "@interpolation" }],
      [/\$[a-zA-Z][\w]*/, "variable"],
      [/[^\\`$]+/, "string"],
      [/@escapes/, "string.escape"],
      [/\$/, "string"],
      [/`/, "string", "@pop"],
    ],
    template: [
      [/\}/, { token: "delimiter.interpolation", next: "@pop" }],
      { include: "root" },
    ],
    interpolation: [
      [/\)/, { token: "delimiter.interpolation", next: "@pop" }],
      [/\(/, { token: "@brackets", next: "@interpolation_group" }],
      { include: "root" },
    ],
    interpolation_group: [
      [/\)/, { token: "@brackets", next: "@pop" }],
      [/\(/, { token: "@brackets", next: "@interpolation_group" }],
      { include: "root" },
    ],
  },
};

/** Registers the Lina language with a Monaco instance. */
export function registerLanguages(monaco) {
  monaco.languages.register({ id: "lina", extensions: [".lina"] });
  monaco.languages.setMonarchTokensProvider("lina", lina);
  monaco.languages.setLanguageConfiguration("lina", {
    comments: { lineComment: "//", blockComment: ["/*", "*/"] },
    brackets: [["{", "}"], ["[", "]"], ["(", ")"]],
    autoClosingPairs: [
      { open: "{", close: "}" }, { open: "[", close: "]" }, { open: "(", close: ")" },
      { open: "\"", close: "\"" }, { open: "'", close: "'" }, { open: "`", close: "`" },
    ],
  });
}
