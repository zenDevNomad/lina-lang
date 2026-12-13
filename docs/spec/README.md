# Lina specification v1 <a id="spec"></a>

This is the normative specification of the Lina language: its syntax and semantics, the data formats and the error codes.

## 0.1 Scope <a id="spec.scope"></a>

Lina is a data transformation language. A Lina module is a `.lina` file with an optional header (`%lina <level>`, inputs, outputs, types, imports and declarations) and a body expression after `---`.

This specification covers:

| Chapter | Contents |
| --- | --- |
| [1 Lexical structure](lexical.md#lex) | Tokens: whitespace, comments, identifiers, keywords, literals, operators |
| [2 Syntax](syntax.md#syntax) | Headers and directives, the EBNF grammar, precedence, selectors, patterns, type expressions |
| [3 Static semantics](static.md#static) | Language levels, modules and name resolution, the type language, the type checker and its gating |
| [4 Dynamic semantics](dynamic.md#dyn) | Evaluation, the value model, null, equality, ordering, numbers, coercion, strings, temporal values, limits, the runtime error model |
| [5 Formats](formats.md#formats) | How each codec maps bytes to values and back, with its reader and writer properties |
| [6 Errors](errors.md#errors) | Error code families, diagnostics, exit codes and the code catalogue |

It does not cover the functions of the standard library one by one; their reference is generated from the builtin registry ([reference/stdlib.md](../reference/stdlib.md)). Nor does it cover host APIs ([hosts.md](../hosts.md)) or the command line ([cli.md](../cli.md)), except where they decide behaviour, such as the exit codes.

The corpus in `tests/corpus` is the conformance suite for this specification.

## 0.2 Conformance <a id="spec.conformance"></a>

The key words MUST, MUST NOT, REQUIRED, SHOULD, SHOULD NOT, RECOMMENDED, MAY and OPTIONAL are used as described in RFC 2119 and RFC 8174 when, and only when, they appear in capitals.

- A conforming **implementation** accepts every script this specification defines as valid, rejects every script it defines as invalid with the code it names, and gives every valid script the result this specification defines. Lina is the reference implementation.
- A conforming **script** uses only the syntax and behaviour defined here. A script that relies on behaviour marked as unspecified or implementation-defined is not portable across releases.
- Text marked *Note* and the examples are informative. Everything else is normative.
- Where this specification and the implementation disagree, one of them has a bug. Behaviour that is not described here is unspecified.

## 0.3 Versioning <a id="spec.versioning"></a>

This is version 1 of the specification. It describes Lina language level `0.1`.

- Scripts declare the level they were written for: `%lina 0.1`. The rules for unknown and newer levels are in [3.1](static.md#static.levels).
- Language levels, the SemVer policy, what is covered by the stability promise and how deprecations work are defined in [stability.md](../stability.md).
- Section keys (below) are stable: a key keeps naming the same rule in later versions of this specification, even when sections are renumbered. Tools and conformance cases SHOULD refer to sections by key, for example `dynamic.md#dyn.null`.

## 0.4 Section keys <a id="spec.keys"></a>

Every numbered section starts with an anchor whose `id` is its key. Link to a section as `<chapter file>#<key>`.

| Key | Section | Title |
| --- | --- | --- |
| `lex` | [1](lexical.md#lex) | Lexical structure |
| `lex.whitespace` | [1.1](lexical.md#lex.whitespace) | Whitespace and line breaks |
| `lex.comments` | [1.2](lexical.md#lex.comments) | Comments |
| `lex.identifiers` | [1.3](lexical.md#lex.identifiers) | Identifiers |
| `lex.keywords` | [1.4](lexical.md#lex.keywords) | Keywords |
| `lex.literals.string` | [1.5](lexical.md#lex.literals.string) | String literals |
| `lex.literals.number` | [1.6](lexical.md#lex.literals.number) | Number literals |
| `lex.literals.regex` | [1.7](lexical.md#lex.literals.regex) | Regex literals |
| `lex.literals.temporal` | [1.8](lexical.md#lex.literals.temporal) | Temporal literals |
| `lex.operators` | [1.9](lexical.md#lex.operators) | Operators and punctuation |
| `syntax` | [2](syntax.md#syntax) | Syntax |
| `syntax.header` | [2.1](syntax.md#syntax.header) | Header |
| `syntax.lina` | [2.2](syntax.md#syntax.lina) | Expressions |
| `syntax.lina.grammar` | [2.2.1](syntax.md#syntax.lina.grammar) | Grammar |
| `syntax.prec` | [2.3](syntax.md#syntax.prec) | Precedence |
| `syntax.selectors` | [2.4](syntax.md#syntax.selectors) | Selectors |
| `syntax.patterns` | [2.5](syntax.md#syntax.patterns) | Patterns |
| `syntax.types` | [2.6](syntax.md#syntax.types) | Type expressions |
| `static` | [3](static.md#static) | Static semantics |
| `static.levels` | [3.1](static.md#static.levels) | Language levels |
| `static.levels.deprecation` | [3.1.1](static.md#static.levels.deprecation) | Deprecations |
| `static.modules` | [3.2](static.md#static.modules) | Modules and name resolution |
| `static.modules.forms` | [3.2.1](static.md#static.modules.forms) | Import forms |
| `static.modules.paths` | [3.2.2](static.md#static.modules.paths) | Module resolution |
| `static.modules.stdlib` | [3.2.3](static.md#static.modules.stdlib) | The standard library |
| `static.modules.errors` | [3.2.4](static.md#static.modules.errors) | Module errors and cycles |
| `static.modules.names` | [3.2.5](static.md#static.modules.names) | Name resolution |
| `static.types` | [3.3](static.md#static.types) | Types |
| `static.types.builtin` | [3.3.1](static.md#static.types.builtin) | Basic types |
| `static.types.compound` | [3.3.2](static.md#static.types.compound) | Arrays and type values |
| `static.types.objects` | [3.3.3](static.md#static.types.objects) | Object types |
| `static.types.unions` | [3.3.4](static.md#static.types.unions) | Unions, intersections and literal types |
| `static.types.functions` | [3.3.5](static.md#static.types.functions) | Function types |
| `static.types.generics` | [3.3.6](static.md#static.types.generics) | Generics |
| `static.types.aliases` | [3.3.7](static.md#static.types.aliases) | Type aliases and metadata |
| `static.types.lina` | [3.3.8](static.md#static.types.lina) | Imported and input types |
| `static.types.static` | [3.3.9](static.md#static.types.static) | Static types of expressions |
| `static.types.assignability` | [3.3.10](static.md#static.types.assignability) | Assignability |
| `static.check` | [3.4](static.md#static.check) | The type checker |
| `static.check.principles` | [3.4.1](static.md#static.check.principles) | Principles |
| `static.check.inference` | [3.4.2](static.md#static.check.inference) | Inference |
| `static.check.narrowing` | [3.4.3](static.md#static.check.narrowing) | Narrowing |
| `static.check.calls` | [3.4.4](static.md#static.check.calls) | Calls |
| `static.check.operators` | [3.4.5](static.md#static.check.operators) | Operators |
| `static.check.declared` | [3.4.6](static.md#static.check.declared) | Declared types |
| `static.check.selectors` | [3.4.7](static.md#static.check.selectors) | Selectors |
| `static.check.compile` | [3.4.8](static.md#static.check.compile) | Compile-time checks outside the checker |
| `static.gating` | [3.5](static.md#static.gating) | Gating |
| `static.gating.typed` | [3.5.1](static.md#static.gating.typed) | Typed code |
| `static.gating.lina` | [3.5.2](static.md#static.gating.lina) | Errors and warnings |
| `static.gating.strict` | [3.5.3](static.md#static.gating.strict) | Strict mode and tools |
| `static.gating.coercion` | [3.5.4](static.md#static.gating.coercion) | Implicit coercions |
| `dyn` | [4](dynamic.md#dyn) | Dynamic semantics |
| `dyn.eval` | [4.1](dynamic.md#dyn.eval) | Evaluation |
| `dyn.eval.order` | [4.1.1](dynamic.md#dyn.eval.order) | Evaluation order |
| `dyn.eval.laziness` | [4.1.2](dynamic.md#dyn.eval.laziness) | What is lazy |
| `dyn.eval.scoping` | [4.1.3](dynamic.md#dyn.eval.scoping) | Scoping |
| `dyn.eval.functions` | [4.1.4](dynamic.md#dyn.eval.functions) | Functions and closures |
| `dyn.eval.overloads` | [4.1.5](dynamic.md#dyn.eval.overloads) | Overload resolution |
| `dyn.eval.implicit` | [4.1.6](dynamic.md#dyn.eval.implicit) | Implicit lambdas |
| `dyn.eval.recursion` | [4.1.7](dynamic.md#dyn.eval.recursion) | Recursion and `@TailRec` |
| `dyn.values` | [4.2](dynamic.md#dyn.values) | Values |
| `dyn.values.objects` | [4.2.1](dynamic.md#dyn.values.objects) | Objects |
| `dyn.values.keys` | [4.2.2](dynamic.md#dyn.values.keys) | Keys, namespaces and attributes |
| `dyn.values.metadata` | [4.2.3](dynamic.md#dyn.values.metadata) | Metadata |
| `dyn.values.range` | [4.2.4](dynamic.md#dyn.values.range) | Ranges |
| `dyn.values.other` | [4.2.5](dynamic.md#dyn.values.other) | Regex, Type and Function values |
| `dyn.values.temporal` | [4.2.6](dynamic.md#dyn.values.temporal) | Temporal values |
| `dyn.values.binary` | [4.2.7](dynamic.md#dyn.values.binary) | Binary |
| `dyn.null` | [4.3](dynamic.md#dyn.null) | Null |
| `dyn.null.propagate` | [4.3.1](dynamic.md#dyn.null.propagate) | Operations that give null |
| `dyn.null.fail` | [4.3.2](dynamic.md#dyn.null.fail) | Operations that fail on null |
| `dyn.null.bang` | [4.3.3](dynamic.md#dyn.null.bang) | `!` and `default` |
| `dyn.null.arrays` | [4.3.4](dynamic.md#dyn.null.arrays) | Selectors on Arrays and empty selections |
| `dyn.equality` | [4.4](dynamic.md#dyn.equality) | Equality |
| `dyn.equality.rules` | [4.4.1](dynamic.md#dyn.equality.rules) | Rules for `==` |
| `dyn.equality.similar` | [4.4.2](dynamic.md#dyn.equality.similar) | Rules for `~=` |
| `dyn.ordering` | [4.5](dynamic.md#dyn.ordering) | Ordering |
| `dyn.numbers` | [4.6](dynamic.md#dyn.numbers) | Numbers |
| `dyn.numbers.printing` | [4.6.1](dynamic.md#dyn.numbers.printing) | Printing |
| `dyn.numbers.division` | [4.6.2](dynamic.md#dyn.numbers.division) | Division |
| `dyn.numbers.overflow` | [4.6.3](dynamic.md#dyn.numbers.overflow) | Overflow and non-finite results |
| `dyn.numbers.ops` | [4.6.4](dynamic.md#dyn.numbers.ops) | `mod`, `pow` and rounding |
| `dyn.coercion` | [4.7](dynamic.md#dyn.coercion) | Coercion |
| `dyn.coercion.implicit` | [4.7.1](dynamic.md#dyn.coercion.implicit) | Implicit coercions |
| `dyn.coercion.table` | [4.7.2](dynamic.md#dyn.coercion.table) | Coercion table for `as` |
| `dyn.coercion.explicit` | [4.7.3](dynamic.md#dyn.coercion.explicit) | Coercion options |
| `dyn.strings` | [4.8](dynamic.md#dyn.strings) | Strings |
| `dyn.temporal` | [4.9](dynamic.md#dyn.temporal) | Temporal values |
| `dyn.temporal.types` | [4.9.1](dynamic.md#dyn.temporal.types) | Types and offsets |
| `dyn.temporal.arith` | [4.9.2](dynamic.md#dyn.temporal.arith) | Arithmetic |
| `dyn.temporal.shift` | [4.9.3](dynamic.md#dyn.temporal.shift) | `>>` |
| `dyn.temporal.printing` | [4.9.4](dynamic.md#dyn.temporal.printing) | Printing |
| `dyn.limits` | [4.10](dynamic.md#dyn.limits) | Execution limits |
| `dyn.errors` | [4.11](dynamic.md#dyn.errors) | Errors |
| `dyn.errors.model` | [4.11.1](dynamic.md#dyn.errors.model) | Runtime errors |
| `dyn.errors.kinds` | [4.11.2](dynamic.md#dyn.errors.kinds) | Kinds and codes |
| `dyn.errors.catching` | [4.11.3](dynamic.md#dyn.errors.catching) | Catching errors |
| `dyn.errors.fail` | [4.11.4](dynamic.md#dyn.errors.fail) | `fail` and `failIf` |
| `dyn.errors.cli` | [4.11.5](dynamic.md#dyn.errors.cli) | Errors on the command line |
| `formats` | [5](formats.md#formats) | Formats |
| `formats.common` | [5.1](formats.md#formats.common) | Common rules |
| `formats.common.registry` | [5.1.1](formats.md#formats.common.registry) | Registry |
| `formats.common.mime` | [5.1.2](formats.md#formats.common.mime) | MIME type resolution |
| `formats.common.inputs` | [5.1.3](formats.md#formats.common.inputs) | Selecting the input format |
| `formats.common.outputs` | [5.1.4](formats.md#formats.common.outputs) | Selecting the output format |
| `formats.common.properties` | [5.1.5](formats.md#formats.common.properties) | Properties |
| `formats.common.encodings` | [5.1.6](formats.md#formats.common.encodings) | Character encodings and byte order marks |
| `formats.common.metadata` | [5.1.7](formats.md#formats.common.metadata) | Input metadata |
| `formats.common.limits` | [5.1.8](formats.md#formats.common.limits) | Limits |
| `formats.common.streaming` | [5.1.9](formats.md#formats.common.streaming) | Streaming |
| `formats.common.resources` | [5.1.10](formats.md#formats.common.resources) | External resources |
| `formats.common.declared` | [5.1.11](formats.md#formats.common.declared) | Declared input types |
| `formats.json` | [5.2](formats.md#formats.json) | JSON |
| `formats.json.properties` | [5.2.1](formats.md#formats.json.properties) | Properties |
| `formats.json.reader` | [5.2.2](formats.md#formats.json.reader) | Reader |
| `formats.json.numbers` | [5.2.3](formats.md#formats.json.numbers) | Number text |
| `formats.json.writer` | [5.2.4](formats.md#formats.json.writer) | Writer |
| `formats.xml` | [5.3](formats.md#formats.xml) | XML |
| `formats.xml.properties` | [5.3.1](formats.md#formats.xml.properties) | Properties |
| `formats.xml.reader` | [5.3.2](formats.md#formats.xml.reader) | Reader |
| `formats.xml.mapping` | [5.3.3](formats.md#formats.xml.mapping) | Writing values as XML |
| `formats.xml.writer` | [5.3.4](formats.md#formats.xml.writer) | Writer layout and escaping |
| `formats.csv` | [5.4](formats.md#formats.csv) | CSV |
| `formats.csv.properties` | [5.4.1](formats.md#formats.csv.properties) | Properties |
| `formats.csv.reader` | [5.4.2](formats.md#formats.csv.reader) | Reader |
| `formats.csv.writer` | [5.4.3](formats.md#formats.csv.writer) | Writer |
| `formats.yaml` | [5.5](formats.md#formats.yaml) | YAML |
| `formats.yaml.properties` | [5.5.1](formats.md#formats.yaml.properties) | Properties |
| `formats.yaml.reader` | [5.5.2](formats.md#formats.yaml.reader) | Reader |
| `formats.yaml.writer` | [5.5.3](formats.md#formats.yaml.writer) | Writer |
| `formats.text` | [5.6](formats.md#formats.text) | Plain text |
| `formats.text.properties` | [5.6.1](formats.md#formats.text.properties) | Properties |
| `formats.text.reader` | [5.6.2](formats.md#formats.text.reader) | Reader |
| `formats.text.writer` | [5.6.3](formats.md#formats.text.writer) | Writer |
| `formats.binary` | [5.7](formats.md#formats.binary) | Binary |
| `formats.binary.properties` | [5.7.1](formats.md#formats.binary.properties) | Properties |
| `formats.binary.mapping` | [5.7.2](formats.md#formats.binary.mapping) | Reader and writer |
| `formats.urlencoded` | [5.8](formats.md#formats.urlencoded) | URL-encoded forms |
| `formats.urlencoded.properties` | [5.8.1](formats.md#formats.urlencoded.properties) | Properties |
| `formats.urlencoded.reader` | [5.8.2](formats.md#formats.urlencoded.reader) | Reader |
| `formats.urlencoded.writer` | [5.8.3](formats.md#formats.urlencoded.writer) | Writer |
| `formats.properties` | [5.9](formats.md#formats.properties) | Java properties |
| `formats.properties.properties` | [5.9.1](formats.md#formats.properties.properties) | Properties |
| `formats.properties.reader` | [5.9.2](formats.md#formats.properties.reader) | Reader |
| `formats.properties.writer` | [5.9.3](formats.md#formats.properties.writer) | Writer |
| `formats.multipart` | [5.10](formats.md#formats.multipart) | Multipart |
| `formats.multipart.properties` | [5.10.1](formats.md#formats.multipart.properties) | Properties |
| `formats.multipart.reader` | [5.10.2](formats.md#formats.multipart.reader) | Reader |
| `formats.multipart.writer` | [5.10.3](formats.md#formats.multipart.writer) | Writer |
| `formats.lina` | [5.11](formats.md#formats.lina) | Lina literals |
| `formats.lina.properties` | [5.11.1](formats.md#formats.lina.properties) | Properties |
| `formats.lina.writer` | [5.11.2](formats.md#formats.lina.writer) | Writer |
| `formats.lina.reader` | [5.11.3](formats.md#formats.lina.reader) | Reader |
| `formats.ndjson` | [5.12](formats.md#formats.ndjson) | NDJSON |
| `formats.ndjson.properties` | [5.12.1](formats.md#formats.ndjson.properties) | Properties |
| `formats.ndjson.reader` | [5.12.2](formats.md#formats.ndjson.reader) | Reader |
| `formats.ndjson.writer` | [5.12.3](formats.md#formats.ndjson.writer) | Writer |
| `formats.flatfile` | [5.13](formats.md#formats.flatfile) | Flat files |
| `formats.flatfile.properties` | [5.13.1](formats.md#formats.flatfile.properties) | Properties |
| `formats.flatfile.schema` | [5.13.2](formats.md#formats.flatfile.schema) | Schemas |
| `formats.flatfile.copybook` | [5.13.3](formats.md#formats.flatfile.copybook) | COBOL copybooks |
| `formats.flatfile.reader` | [5.13.4](formats.md#formats.flatfile.reader) | Reader |
| `formats.flatfile.writer` | [5.13.5](formats.md#formats.flatfile.writer) | Writer |
| `formats.flatfile.streaming` | [5.13.6](formats.md#formats.flatfile.streaming) | Streaming |
| `formats.excel` | [5.14](formats.md#formats.excel) | Excel |
| `formats.excel.properties` | [5.14.1](formats.md#formats.excel.properties) | Properties |
| `formats.excel.reader` | [5.14.2](formats.md#formats.excel.reader) | Reader |
| `formats.excel.writer` | [5.14.3](formats.md#formats.excel.writer) | Writer |
| `formats.avro` | [5.15](formats.md#formats.avro) | Avro |
| `formats.avro.properties` | [5.15.1](formats.md#formats.avro.properties) | Properties |
| `formats.avro.reader` | [5.15.2](formats.md#formats.avro.reader) | Reader |
| `formats.avro.writer` | [5.15.3](formats.md#formats.avro.writer) | Writer |
| `formats.avro.streaming` | [5.15.4](formats.md#formats.avro.streaming) | Streaming |
| `formats.protobuf` | [5.16](formats.md#formats.protobuf) | Protobuf |
| `formats.protobuf.properties` | [5.16.1](formats.md#formats.protobuf.properties) | Properties |
| `formats.protobuf.reader` | [5.16.2](formats.md#formats.protobuf.reader) | Reader |
| `formats.protobuf.writer` | [5.16.3](formats.md#formats.protobuf.writer) | Writer |
| `errors` | [6](errors.md#errors) | Errors |
| `errors.families` | [6.1](errors.md#errors.families) | Code families |
| `errors.kinds` | [6.2](errors.md#errors.kinds) | Runtime error kinds |
| `errors.diagnostics` | [6.3](errors.md#errors.diagnostics) | Diagnostics |
| `errors.exit` | [6.4](errors.md#errors.exit) | Exit codes |
| `errors.catalogue` | [6.5](errors.md#errors.catalogue) | Catalogue |
