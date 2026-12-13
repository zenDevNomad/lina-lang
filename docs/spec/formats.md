# 5 Formats <a id="formats"></a>

This chapter specifies how Lina turns bytes into values (readers) and values into bytes (writers): how a format is selected, which reader and writer properties each format accepts, and the exact mapping for every format. The formats are JSON, XML, CSV, YAML, plain text, binary, URL-encoded forms, Java properties, multipart, Lina literal syntax, newline-delimited JSON, flat files, Excel, Avro and Protobuf. The corpus in `tests/corpus` covers every format; the flat file, Excel, Avro and Protobuf formats ([5.13](#formats.flatfile) to [5.16](#formats.protobuf)) also have hand-written cases in `tests/formats`, and the `binary-formats` oracle checks them, multipart and binary against encoders and decoders written from the format specifications ([testing](../testing.md)).

The codecs live in the `lina-formats` crate (`crates/lina-formats/src`, one module per format, the registry in `registry.rs` and property handling in `props.rs`). Binding inputs to scripts and writing the script result is done by the `lina` crate (`crates/lina/src/io.rs`) and the command line (`crates/lina-cli`). Errors raised by a codec have the code `LR007` (see [the catalogue](errors.md#errors.catalogue)).

## 5.1 Common rules <a id="formats.common"></a>

### 5.1.1 Registry <a id="formats.common.registry"></a>

Every format has a canonical MIME type, a short id usable wherever a MIME type is expected, and optional aliases:

| Format | Canonical MIME type | Id | Aliases | Any type with this subtype | Suffix | Extensions |
| --- | --- | --- | --- | --- | --- | --- |
| JSON | `application/json` | `json` | `text/json` | yes | `+json` | `json` |
| XML | `application/xml` | `xml` | `text/xml` | yes | `+xml` | `xml` |
| CSV | `application/csv` | `csv` | `text/csv` | yes | | `csv` |
| YAML | `application/yaml` | `yaml` | `text/yaml`, `application/x-yaml`, `text/x-yaml` | no | | `yaml`, `yml` |
| Plain text | `text/plain` | `text` | | no | | `txt` |
| Binary | `application/octet-stream` | `binary` | `application/x-binary` | no | | `bin` |
| URL-encoded | `application/x-www-form-urlencoded` | `urlencoded` | | no | | `urlencoded` |
| Multipart | `multipart/form-data` | `multipart` | `multipart/mixed`, `multipart/related`, `multipart/alternative` (and any `multipart/*`) | no | | `multipart` |
| Java properties | `text/x-java-properties` | `properties` | `application/x-java-properties`, `text/properties` | yes | | `properties` |
| NDJSON | `application/x-ndjson` | `ndjson` | `application/ndjson`, `application/jsonl`, `application/x-jsonlines` | no | | `ndjson`, `jsonl` |
| Lina literals | `application/lina` | `lina` | | yes | | `lina` |
| Flat file | `application/flatfile` | `flatfile` | | no | | |
| Excel (`xlsx` feature) | `application/xlsx` | `excel` | `application/vnd.openxmlformats-officedocument.spreadsheetml.sheet` | no | | `xlsx` |
| Avro (`avro` feature) | `application/avro` | `avro` | `avro/binary`, `application/x-avro-binary` | no | | `avro` |
| Protobuf (`protobuf` feature) | `application/protobuf` | `protobuf` | `application/x-protobuf`, `application/vnd.google.protobuf` | no | | `protobuf` |

The outputs `application/java` and `application/vnd.lina.value` are not data formats: they ask an embedding host for the result as native values, and the host handles them itself ([hosts](../hosts.md)). The command line and `read`/`write` do not know them.

Excel, Avro and Protobuf are cargo features of `lina-formats` and of the `lina` crate (`xlsx`, `avro`, `protobuf`), off by default in those crates. The command line and the browser playground enable all three. Without its feature a format is not in the registry and its MIME type is unknown. The Excel, Avro and Protobuf writers produce bytes: `write` returns a Binary for them, as for `application/octet-stream` and multipart.

### 5.1.2 MIME type resolution <a id="formats.common.mime"></a>

A name selects a format by these rules, applied in order. The format name is case-insensitive and ends at the first `;`. The selected reader or writer handles the remaining MIME parameters.

1. A name without `/` MUST be one of the ids in the table; nothing else matches (`yml` is unknown).
2. The canonical type or an alias selects its format.
3. Any `multipart/*` type selects multipart.
4. For a format marked "any type", a type with the same subtype and any type part selects it: `text/json`, `foo/csv` and the misspelled `applicaton/json` all select their formats. `foo/yaml`, `foo/plain` and `foo/octet-stream` do not.
5. A subtype ending in a structured-syntax suffix selects that format: `application/hal+json` is JSON, `application/soap+xml` is XML.
6. Otherwise the type is unknown, which is an `LR007` error ("unknown content type `foo/bar`; supported content types are …").

<!-- test -->
```lina
output application/vnd.api+json indent=false
---
{a: 1}
```

```json
{"a":1}
```

Rule 4 accepts any type part for these subtypes (corpus `formats/json-output-unregistered-type-json-subtype`, `formats/json-output-vendor-json-mime`).

In `input` and `output` directives the MIME type is a bare token: a `;` parameter is a syntax error there. The `read` and `write` functions accept parameters in the string (`"application/json; charset=UTF-8"`), which are ignored for selection. For multipart output the given subtype (`multipart/mixed`, …) is kept for the body.

### 5.1.3 Selecting the input format <a id="formats.common.inputs"></a>

An input given as bytes is read in the format chosen as follows, first match wins:

1. The media type of the script's `input` directive for that name (`input payload application/json`). It wins over everything the host says.
2. The media type the host supplies with the bytes. The `lina run` and `lina eval` commands derive it from the file extension using the "Extensions" column of [5.1.1](#formats.common.registry), ignoring case (`.yml` is YAML, `.lina` is Lina literals, `.jsonl` is NDJSON). Standard input (`-i name=-`) is JSON unless `--stdin-format` names a media type or an extension.
3. Otherwise reading fails with `LR007`: "the input `NAME` has no media type; declare it with an `input` directive". An unknown file extension therefore requires an `input` directive.

Literal inputs on the command line (`lina run -li name=…`, `lina eval --payload …` and `--input name=…`) are not bytes in a format: their text is always read as JSON, whatever the script's `input` directive says, and text that is not JSON fails with `LI003` before the run. The value must then have the input's declared type, as a value a host passes must.

An input that an `input` directive declares MUST be given. A run that does not give it fails before the script runs, with `LI007` ("the input `payload` is declared as CSV (`application/csv`), but the run does not give it"), on the command line and in every embedding host alike; it is never read as empty content, so a forgotten payload cannot silently become `[]`. To read a declared input as empty, give it empty content (on the command line an empty file, such as `-i payload=/dev/null`). A script given to `lina::Runtime::eval` or `run` fails the same way, with the message in its result. An input the script only uses, without declaring it, is not checked: using it fails when it runs (`LR004`, [3.2.5](static.md#static.modules.names)). (Corpus `formats/declared-csv-input-without-content`, `formats/declared-csv-input-empty-content`.)

The format library itself never looks at file names; extension mapping is a host convention.

```lina
%lina 0.1
input payload application/json
output application/json
---
payload.a
```

With `-i payload=data.txt`, where the file holds `{"a":1}`, the directive makes the text file JSON and the output is `1`; without the directive the payload is the string `"{\"a\":1}"` (corpus `formats/text-to-json-input-directive-override`).

The `read` function reads a String or Binary in the MIME type of its second argument (default `application/lina`), with reader properties from an optional third argument.

A Binary supplies the encoded bytes. A String is already decoded. Lina validates the encoding name and keeps the text as given. In URL-encoded forms the encoding still applies to the escaped bytes. Flat files interpret their fields by byte position.

The reader properties of an `input` directive apply to that input. A host MAY add further reader properties; they come after the directive's and so win for the same name.

### 5.1.4 Selecting the output format <a id="formats.common.outputs"></a>

The script result is written in the format of the `output` directive. Without one the output is `application/json` with default properties. `lina::Runtime::run` writes `application/lina` when the script it runs has no `output` directive. The `write` function takes the MIME type as its second argument (default `application/lina`, so `write({a: 1})` is `"{\n  a: 1\n}"`) and writer properties as an optional third argument, an object.

For a text format `write` returns a String with UTF-8 or US-ASCII and a Binary with every other output encoding, even for an all-ASCII document. URL-encoded output is always ASCII. The return type is independent of the characters in any one record.

When an `application/lina` output is written for a script that declares namespaces, the output starts with a header (`%lina 0.1`, one `ns prefix uri` line per declared namespace, `---`, each on its own line); see [5.11.2](#formats.lina.writer).

### 5.1.5 Properties <a id="formats.common.properties"></a>

Reader and writer properties configure a codec. In directives they follow the MIME type as a comma-separated list of `name=value` pairs:

```lina
output application/csv separator=";", header=false, lineSeparator="\r\n"
---
[{a: 1, b: 2}]
```

```text
1;2\r\n
```

- A property name consists of letters, digits, `_`, `-` and `.`. Pairs are separated by commas or spaces: `indent=false skipNullOn="arrays"` is `indent=false, skipNullOn="arrays"`. Text that is no pair, such as `header false` or `indent = false`, is `LC002`.
- A directive value is `true`, `false`, a number (optionally negated), a double-quoted string with the escapes of [2.1](syntax.md#syntax.header), or a bare word: any other text up to the next comma or space is a String (`separator=|`), `null` and `'` included. A quoted value is literal text: `$` does not interpolate there, so `defaultNamespace="$(x)"` is the text `$(x)`. A value of the wrong kind for its property is `LC002` (below).
- When a name is given more than once, the last value wins.
- The `read` and `write` functions take the properties as an object whose values may be computed (`write(x, "json", {indent: 1 == 2})`).

Every property is validated against the codec's list (given per format in this chapter) before reading or writing:

- An unknown name MUST be an error: ``unknown writer property `bogus` for JSON; known properties are `writeAttributes`, `indent`, …`` listing the codec's properties in order.
- A value of the wrong type MUST be an error: ``` `1` is not a valid value for the writer property `indent`: expected a Boolean```. The types are Boolean, String and Number; a property whose value is `null` has the wrong type for all of them.
- In an `input` or `output` directive these are compile errors (`LC002`): `lina check` reports them, and a run stops before anything is read or evaluated. An unknown format in a directive is an `LC002` error too. Inside `read`/`write` they are `LR007` runtime errors of the call (exit code 1), and `read` of a String names the text and the format first: ``cannot read `<text>` as JSON: …``.

Reader and writer lists differ: `encoding` is a writer property of JSON, but `input payload json encoding="UTF-8"` is an error.

Some String properties take one of a fixed set of values, matched ignoring ASCII case: `skipNullOn` (JSON, NDJSON, YAML, XML), the XML writer's `inlineCloseOn` and `onInvalidChar`, and the flat file `missingValues`, `recordParsing` and `recordTerminator`, among others. Another value MUST be an error, in a directive as well: ``` `blanks` is not a valid value for the reader property `missingValues`: expected one of `none`, `spaces`, `zeroes`, `nulls` ```. `dataFormatsDescriptor()` lists these values as the property's `possibleValues`.

Two properties only ask the command line to stream; they never change the value read or the bytes written:

| Property | Type | Meaning |
| --- | --- | --- |
| `deferred` | Boolean | Writer property of JSON, NDJSON, CSV and XML, the writers that can write record by record. It never changes the bytes written; on the command line `deferred=true` requests streaming ([5.1.9](#formats.common.streaming)). Other writers do not have it. |
| `streaming` | Boolean | Reader property of JSON, NDJSON, CSV, XML, flat files and Avro, the readers that can read record by record. On the command line `streaming=true` on the `payload` input requests streaming. |

### 5.1.6 Character encodings and byte order marks <a id="formats.common.encodings"></a>

Charsets are named by their standard names, case-insensitively: `UTF-8`, `UTF-16` (reads a BOM, big endian without one; writes a big-endian BOM before the first character, so an empty document is no bytes), `UTF-16BE`, `UTF-16LE`, `UTF-32`, `UTF-32LE`, `ISO-8859-1` (and aliases such as `latin1`, `cp819` and `ISO8859_1`), `US-ASCII`, `windows-1252`/`cp1252`, and any WHATWG label. An unknown name is an error ("unknown character encoding `NAME`").

- A `charset` parameter on a text MIME type selects the encoding for a Binary input or for output. Parameter names are case-insensitive and the value can be quoted. An explicit `encoding` property wins. For example, `write("é", "text/plain; charset=ISO-8859-1")` gives the single byte `E9`. Readers that require UTF-8 receive the transcoded text. The same rules apply to streamed records. A binary container ignores `charset`.
- Writers with an `encoding` property (JSON, XML, CSV, YAML, text, properties, NDJSON, flat files) encode their text in it; the default is UTF-8. URL-encoded forms are the exception: their text is always ASCII, and `encoding` is the charset of the bytes behind the `%XX` escapes, on the reader too ([5.8.1](#formats.urlencoded.properties)). No writer loses a character the charset cannot represent: JSON, NDJSON and properties write it as `\uXXXX` escapes (a surrogate pair above U+FFFF), YAML as a `\x`, `\u` or `\U` escape in a double-quoted string, and XML as a character reference ([5.3.4](#formats.xml.writer)); in CSV, plain text, URL-encoded forms and flat files it MUST be an error ("cannot write the character `€` (U+20AC) in ISO-8859-1"). No writer emits a BOM except for `UTF-16`, and the URL-encoded writer never does: its UTF-16 escapes are big endian without one.
- Readers decode UTF-8, except XML, which detects its encoding ([5.3.2](#formats.xml.reader)), and CSV, plain text and flat files, which have an `encoding` property; the URL-encoded reader decodes its `%XX` escapes in its `encoding`; the multipart reader decodes each part's `charset` parameter.
- BOM handling differs per format: JSON, NDJSON, properties and URL-encoded forms skip one leading UTF-8 BOM; CSV and plain text use a BOM that fits their `encoding` to choose the encoding and drop it (under UTF-8, the default, any UTF-8, UTF-16 or UTF-32 BOM; under UTF-16, UTF-16BE or UTF-16LE a UTF-16 BOM; under UTF-32BE or UTF-32LE a UTF-32 BOM), while under any other encoding the BOM's bytes are text in that encoding; YAML skips one and rejects a second; XML uses any UTF-8, UTF-16 or UTF-32 BOM to choose the encoding; binary keeps it as data; `application/lina` input with a BOM is an error.
- Input that is not valid in its encoding MUST be an error, never replaced with U+FFFD or dropped: in JSON, NDJSON, CSV, plain text, properties, URL-encoded forms (in the escaped bytes too), YAML, XML, `application/lina`, multipart headers and parts, the text fields of flat files (a byte a single-byte charset does not map, such as one above 0x7F in US-ASCII, too), Avro and Protobuf strings, and the schemas, copybooks and workbook parts a codec reads. The error gives the byte offset, or the line and column.
- A Binary written as text (by plain text, Excel, a flat file `String` field or a multipart header) MUST be valid UTF-8; other bytes are an error ("cannot write the Binary as text: its bytes are not valid UTF-8 (offset 3)"), as for `as String`. The writers that write a Binary as Base64 are not affected.

### 5.1.7 Input metadata <a id="formats.common.metadata"></a>

A value read from an input carries the metadata `{encoding, mediaType}`: `encoding` is the reader's `encoding` property, the MIME `charset` or `UTF-8`, in that order, `mediaType` the type as declared (the canonical type when an id was used). The value's own metadata from the reader (`cdata`, `docType`, `documents`, …) follows and wins on a name clash. When the script reads metadata, `raw` holds the input bytes as a Binary. `output application/lina` prints the metadata without `raw`:

```lina
output application/lina
---
payload
```

With a `.txt` input holding `{"a":1}`: `"{\"a\":1}" as String {encoding: "UTF-8", mediaType: "text/plain"}`.

### 5.1.8 Limits <a id="formats.common.limits"></a>

Readers MUST NOT recurse without bound and MUST run in time linear in the input. Nesting of arrays, objects or elements deeper than 1000 levels is an `LR007` error ("the data is nested more than 1000 levels deep"), at every depth past the limit; writers apply the same limit to any value, however deep a script built it ([4.10](dynamic.md#dyn.limits)), counting metadata nested in metadata and multipart bodies nested in parts as levels too. A host MAY change the JSON reader's limit for its inputs, streamed payloads and `read` (`Limits::max_json_depth`, `--max-json-depth`); the message then names that limit. YAML counts depth in its own way ([5.5.2](#formats.yaml.reader)). XML additionally limits attributes ([5.3.2](#formats.xml.reader)); XML and YAML limit entity and alias expansions with `maxEntityCount`, and XML also the text the expansions add with `maxEntitySize`; CSV limits the empty fields it adds to short rows with `maxFilledFields`. A number of more than 100,000 significant digits, or beyond the other bounds of [4.6.3](dynamic.md#dyn.numbers.overflow), is an `LR007` error when the JSON, YAML or Lina reader reads it ("the number `999…` has more than 100000 digits, the most a Lina number has"); the reader finds it before it parses the number, so reading stays linear. The flat file, Excel, Avro and Protobuf codecs have the limits given in their sections; a resource they load ([5.1.10](#formats.common.resources)) is at most 16 MiB.

### 5.1.9 Streaming <a id="formats.common.streaming"></a>

The JSON, NDJSON, CSV, XML, flat file and Avro codecs can read a document record by record (the items of a top-level JSON array or of the array at a path of objects, NDJSON lines, CSV rows, XML elements selected by a path such as `payload.root.*item`, flat file records of a schema without a structure, the values of an Avro object container file), and the JSON, NDJSON, CSV and XML writers can write a top-level array record by record. The bytes written MUST equal those of writing the whole array at once. Which scripts stream, and how the command line enables it (`--stream`, `streaming=true`, `deferred=true`), is described in `docs/cli.md` ("Streaming"). Streaming never changes the value a reader produces.

### 5.1.10 External resources <a id="formats.common.resources"></a>

Some properties name a file the codec needs: the flat file `schemaPath`, the Avro `schemaUrl` and the Protobuf `descriptorUrl`. The codec does not open files itself; the host supplies a resource loader (`lina_formats::ResourceLoader`), and without one the property is an `LR007` error ("the host gives no access to resources"). The standard hosts resolve a name as follows:

- An optional `classpath://` or `classpath:` prefix and leading slashes are removed; the rest MUST be a relative path without `..` (other URLs are not found).
- For the `input` and `output` directives of a script, the path is looked up in the script's directory and then in the module roots (`--path`), and is read inside one of them by the rules for files below, as module files are. A script given as text, compiled by an engine without module roots, reads no resources. The external schemas of `schema … from "…"` declarations are looked up in the same order ([2.1](syntax.md#syntax.header)).
- For the `read` and `write` functions, the path is looked up in the host's classpath, which for `lina run` is the module roots, as for `readUrl("classpath://…")`.
- A name that resolves nowhere is an `LR007` error: "cannot find the resource `NAME`".

`readUrl` reads `classpath://` URLs from the host's classpath; a path with `..`, or one that leads out of the classpath through a link, is `LR009`. A `file:` URL is read only when the host grants a file root (`StandardHost::file_root`, `lina run --file-root DIR`): `file:relative/path` is resolved against the root, `file:/abs`, `file:///abs` and `file://localhost/abs` are absolute, `%XX` escapes are decoded once, and the path MUST be inside the root. Any other host name, escapes that are not UTF-8, a path outside the root, or no root at all is `LR009`; a missing file is `LR008` ("cannot find the file `NAME`"). The media type comes from the call or the file's extension.

Every file a script reads (modules, schemas, resources, `readUrl`, `Multipart::file`) is read by the same rules:

- `.` and `..` are resolved by the path's text first. A path that is then outside every directory the host grants is refused without looking at the file system, so the error is the same whether or not a file is there.
- The file is opened inside its directory one component at a time. A symbolic link is followed only when its target is relative and stays inside that directory; an absolute link is refused even when it points inside. No check can be raced by swapping a link, because the check is the open.
- Only a regular file is read. A directory, FIFO, socket or device is not found, and reading never waits for one. A loop of links is not found.
- A hard link is the file itself: a file hard-linked into a granted directory is readable there.

### 5.1.11 Declared input types <a id="formats.common.declared"></a>

An `input` directive with a type (`input payload: Array<Row> format application/csv`) or a schema (`input payload schema Order`) declares the type of the input's value. The host checks the value against it before the script runs; a value that does not meet it is `LI006` ([errors](errors.md#errors.catalogue)), whose message names the input, the path into the value (`payload[2].qty` for row 2, column `qty`; `payload.order.line[1].@sku` in XML) and the value, with a help line. What meets a type depends on what the format can hold:

- **Formats that have only text** give Strings for every scalar: CSV, XML (element text and attribute values), Java properties, URL-encoded forms and plain text. In these, text at a position where the declared type has a scalar type is read as that type, exactly as `text as T` reads it ([4.7.2](dynamic.md#dyn.coercion.table)): a Number in Lina number syntax (`12`, `-3.5`, `1.2e3`), a Boolean from `true` or `false` in any case, dates, times, date-times and periods in ISO 8601 (`2024-05-01`, `PT6H`). The script sees the converted values, so `row.qty * 2` works on a CSV column declared `qty: Number`, and the types the checker gives the input hold at run time.
- The **metadata of the declared type** are options, as for `as` ([4.7.3](dynamic.md#dyn.coercion.explicit)): with `type DeDate = Date {format: "dd.MM.yyyy"}` the text `24.12.2024` reads as that date, and with `Number {format: "#,##0.00"}` the text `1,250.50` reads as `1250.5`. The options of `as` among them (`format`, `locale`, `unit`, …) become the value's metadata, as `as` attaches them. Constraints from external schemas (`minimum`, `maxLength`, …) are checked on the converted value.
- A **literal type** is met by text that reads as the literal (`"2"` for `1 | 2`, which gives the Number `2`). A **union** first looks for a member the value already belongs to, as `as` does, so a union with `String` keeps the text; otherwise the first member the text reads as wins.
- A **whole text input** (a plain text input, or a `text/plain` multipart part) that does not read as its declared type because it ends with a line break is read without that one trailing line break (`\n` or `\r\n`), so a file holding `42` and a newline meets `Number`. A `String` keeps the line break, and a second line break is not dropped.
- **Empty text** stays empty where the declared type accepts a String. Otherwise it becomes `null` if the type takes `null` (`Number | Null`) or the field is optional (`qty?: Number`). For any other type it is `LI006` ("the value is empty, and Number does not take null"). On an XML input with a declared type, `<name/>` supplies empty text by default. An explicit `nullValueOn` overrides that default. An element with `xsi:nil="true"` supplies null, so a required `String` rejects it.
- Text that does not read as the type is `LI006` ("cannot convert String `"two"` to Number"), with a help line on how the type reads text.
- A field declared as an **array** is met, in a format that has only text, by its key repeated or given once (`<tag>a</tag><tag>b</tag>`). XML and URL-encoded inputs keep the keys separate, including the attributes of each XML element. The selector `.tag` gives the first value and `.*tag` gives all of them. A format with typed values MUST hold it as an array: one value, or the key repeated, is `LI006` ("expected Array, got \"abc\"").
- A field that is not declared `name*: T` MUST appear once, in every format, as for `is` ([3.3.3](static.md#static.types.objects)): `{"n": 1, "n": 2}` does not meet `{ n: Number }`.
- A declared field that is not optional MUST be present, also when its type takes `null`: `{}` does not meet `{ a: Number | Null }`, as for `is`; `{ a?: Number }` lets it be missing.
- Positions the declared type leaves open (`Any`, fields an open object type does not name) keep their text, and an input without a declared type is read as it is: Lina does not guess types.
- **Multipart** messages are text, and the content of each part follows the rule of its own format: a `text/plain` part is text, a JSON part is typed.
- **Flat files** are text as well: the fields their schema types are already Numbers or Booleans and are left as they are; the fields it leaves as text are read as the declared type.
- **Formats with typed values** (JSON, NDJSON, YAML, Excel, Avro, Protobuf, Lina literals), and values a host passes as values rather than bytes, MUST already hold the declared types. Text where a Number is declared is data typed wrongly at its source, so it stays `LI006` ("expected Number, got "3""), and the help says that the format has typed values. The rule is: text is converted only where the format can hold nothing else.

A streamed payload ([5.1.9](#formats.common.streaming)) is read as its declared type record by record, with the same values and errors as the whole document: the item type of a declared array for the head `payload`, or the type of the field a head such as `payload.orders.*order` ends at. A declared type that checks more than the records (another field along the path, required or optional, unless its type is `Any`; a closed object; a count of items) does not stream; the document is read as a whole.

External input schemas use the same rules. Lina checks every constraint alongside a `$ref`, `allOf`, `anyOf`, `oneOf`, scalar `enum` or `const`. `oneOf` requires exactly one match, even if two branches describe the same type. Each `allOf` member checks its own closed fields. Required names must be present even if they are absent from `properties`. `additionalProperties` can allow, reject or type the remaining names.

The supported bounds include string length and `pattern`, inclusive and exclusive number bounds, `integer`, `multipleOf`, array length, `uniqueItems` and object property counts. Patterns use the regular expression syntax of the `regex` engine. Lina reports invalid bounds, unknown types, invalid patterns and unsupported validation keywords such as `not` and `patternProperties` at the declaration (`LC020`). Annotations such as `description` and `format` do not add validation.

For XSD, elements map to fields, attributes to `@name` and simple content to `#text`. Repeated elements keep their occurrence bounds. Integer types keep their numeric ranges and restrictions inherit their base constraints. A simple `choice` requires exactly one of its named elements. The importer maps types and checks values. It does not validate document order or implement the full XSD standard.

The checker warns when the format can never give the declared type (`LC025`, [3.4.6](static.md#static.check.declared)): an object or array type for a CSV field, a CSV input that is not declared as an array, an XML input that is not declared as an object.

### 5.1.12 Writing typed formats <a id="formats.common.typed"></a>

Writers whose format has typed fields (Avro, Protobuf, flat files, Excel) follow Lina's explicit conversions ([4.7](dynamic.md#dyn.coercion)): a value MUST have the type its field holds, and is never converted implicitly (a String is not a number, a Number not a string). No writer rounds a number or changes it to fit: a number with more decimal places than its field allows, a decimal with more digits than its precision, a float beyond its range and a number an Excel cell cannot hold exactly are errors naming the value's path. The one exception is the binary floating point fields of Avro and Protobuf (`float`, `double`), which take a number rounded once to the nearest value they hold ([5.15.3](#formats.avro.writer), [5.16.3](#formats.protobuf.writer)). Round or convert in the script instead (`round`, `as String`).

## 5.2 JSON <a id="formats.json"></a>

MIME type `application/json`, alias `text/json`, any `*/json`, suffix `+json`.

### 5.2.1 Properties <a id="formats.json.properties"></a>

| Side | Property | Type | Default | Meaning |
| --- | --- | --- | --- | --- |
| reader | `streaming` | Boolean | `false` | On the command line, requests streaming ([5.1.9](#formats.common.streaming)). |
| writer | `indent` | Boolean | `true` | Pretty output; `false` writes everything on one line. |
| writer | `skipNullOn` | String | none | `"arrays"` drops null array items, `"objects"` drops entries with a null value, `"everywhere"` both. |
| writer | `writeAttributes` | Boolean | `false` | Writes key attributes as `"@name"` members, the value as `"__text"`. |
| writer | `duplicateKeyAsArray` | Boolean | `false` | Repeated keys of an object become one key with an array of their values, at the position of the first. |
| writer | `encoding` | String | `UTF-8` | Output charset. |
| writer | `deferred` | Boolean | `false` | On the command line, requests streaming ([5.1.9](#formats.common.streaming)). |

### 5.2.2 Reader <a id="formats.json.reader"></a>

Objects become objects (entry order and duplicate keys kept), arrays become arrays, strings strings, `true`/`false` booleans, `null` null, and numbers exact decimal numbers with their scale (`1e30` is `1E+30`, `12345678901234567890123` stays exact). An unpaired surrogate escape (`"\ud83d"`) is an error, as is malformed UTF-8 ("the string ending here is not valid UTF-8"). Every character JSON allows in a string is kept, U+FFFF included.

The reader is strict (RFC 8259) for every document: script inputs, streamed or not, `read(text, "application/json")`, NDJSON lines and multipart parts. Commas between items and entries are required; a trailing comma, an unclosed container, a number with a leading zero (`01`) and any text after the value are errors (`formats/json-read-trailing-content`, `formats/json-input-missing-comma-read-twice`, `formats/json-input-missing-comma-read-once`). A streamed input is checked to its end as well, so a truncated array fails after its last complete record instead of ending the records early. A number too large for Lina's numbers (`1e999999999`) is an error that says so.

An empty input is an error ("unexpected end of the input, expected a value"). Duplicate keys are kept as repeated entries; a single-value selector (`payload.a`) gives the first, the multi-value selector (`payload.*a`) all of them (corpus `formats/json-input-duplicate-keys-selector`).

### 5.2.3 Number text <a id="formats.json.numbers"></a>

A number read from a JSON input remembers the text it was written as when that differs from its canonical form (`1.50`, `2.0`, `1.0E-12`, `-0`). The JSON writer MUST print that text again for a number that reaches it unchanged; any computation (arithmetic, comparison, `as String`, `sum`, …) produces a number without text, even of one number (`sum([1.50])` writes `1.5`), printed canonically. Inputs keep the text however often the script uses them and whether or not they stream; `read` keeps no text.

```lina
output application/json indent=false
---
[payload, payload]
```

With the input `[1.50, 1e30, -0]` this writes `[[1.50,1e30,-0],[1.50,1e30,-0]]`, and the script `payload` alone writes `[1.50,1e30,-0]` (corpus `formats/json-to-json-number-preservation`).

### 5.2.4 Writer <a id="formats.json.writer"></a>

- Objects write `"key": value`, keys being the local name (namespaces and attributes are dropped unless `writeAttributes=true`). Duplicate keys are written repeatedly.
- Pretty output indents by two spaces per level. There is never a trailing newline.
- Compact output (`indent=false`) has no spaces between tokens: `{"a":1,"b":[1,2]}`.
- Numbers print in canonical form (see [chapter 4](dynamic.md#dyn)), or their source text ([5.2.3](#formats.json.numbers)).
- Strings escape `"`, `\`, the short escapes `\b \t \n \f \r`, and as `\uXXXX` (lower-case hex) the other C0 controls, U+007F to U+009F, U+00AD, U+0600 to U+0604, U+070F, U+17B4, U+17B5, U+200C to U+200F, U+2060 to U+206F, U+FEFF and U+FFF0 to U+FFFF. `/` and all other characters are written as they are, except characters the output `encoding` cannot represent, which are written as `\uXXXX` escapes of their UTF-16 units (`{a: "é€"}` in ISO-8859-1 is `{"a": "é\u20ac"}`).
- Dates, times, periods, regexes (their source), keys, types (their name) and other scalars write as JSON strings of their Lina text, in their `format` metadata when they have one. Ranges write as arrays. Binaries write as Base64 text (`"aGk="`), or as upper-case hexadecimal when their metadata has `base: "16"`, so no bytes are lost. Empty arrays and objects write as `[]` and `{}`.
- Functions are an error ("cannot write a Function as JSON").

<!-- test -->
```lina
output application/json duplicateKeyAsArray=true
---
{a: 1, b: [], a: 2}
```

```json
{
  "a": [
    1,
    2
  ],
  "b": []
}
```

## 5.3 XML <a id="formats.xml"></a>

MIME type `application/xml`, alias `text/xml`, any `*/xml`, suffix `+xml`.

### 5.3.1 Properties <a id="formats.xml.properties"></a>

| Side | Property | Type | Default | Meaning |
| --- | --- | --- | --- | --- |
| reader | `supportDtd` | Boolean | `false` | Apply the internal DTD subset (entities, attribute defaults). |
| reader | `maxEntityCount` | Number | `1000000` | Most entity expansions per document, nested ones and parameter entities included; negative means unlimited. |
| reader | `maxEntitySize` | Number | `67108864` | Most bytes of replacement text the entity expansions of a document add in all (64 MiB), nested ones, parameter entities and attribute values included; negative means unlimited. |
| reader | `encoding` | String | detected | Input charset when there is no byte order mark. |
| reader | `maxAttributeSize` | Number | `524288` | Longest attribute value in UTF-16 units; negative means unlimited. |
| reader | `nullValueOn` | String | `"blank"` | `"blank"`: blank text is null; `"empty"`: only empty text is null and all whitespace is kept; `"none"`: nothing is null. |
| reader | `streaming` | Boolean | `false` | On the command line, requests streaming ([5.1.9](#formats.common.streaming)). |
| writer | `writeDeclaration` | Boolean | `true` | Write `<?xml version='1.0' encoding='…'?>`. |
| writer | `doubleQuoteInDeclaration` | Boolean | `false` | Use double quotes in the declaration. |
| writer | `indent` | Boolean | `true` | Pretty output. |
| writer | `encoding` | String | `UTF-8` | Output charset, also named in the declaration. |
| writer | `escapeGT` | Boolean | `false` | Escape every `>`, in text and attribute values. |
| writer | `escapeCR` | Boolean | `true` | Escape `\r` in text (attribute values always escape it). |
| writer | `defaultNamespace` | String | | URI of a default namespace for keys without namespace. |
| writer | `inlineCloseOn` | String | `"empty"` | `"empty"` writes `<a/>` for empty elements, `"none"` writes `<a></a>`. |
| writer | `onInvalidChar` | String | `"error"` | `"error"`: characters XML does not allow in text are an error; `"ignore"` drops them; `"base64"` writes such text as base64. |
| writer | `writeNilOnNull` | Boolean | `false` | Write null as `xsi:nil="true"`. |
| writer | `skipNullOn` | String | | `"elements"`, `"attributes"` or `"everywhere"` drops null elements, attributes or both. |
| writer | `deferred` | Boolean | `false` | On the command line, requests streaming ([5.1.9](#formats.common.streaming)). |

### 5.3.2 Reader <a id="formats.xml.reader"></a>

**Encoding.** A UTF-8, UTF-16 or UTF-32 byte order mark decides the encoding and wins over the declaration: the byte order mark is unambiguous, so the choice is deterministic, not a guess. Without one, Lina uses the `encoding` property or the MIME `charset`. If neither is given, Lina reads the XML declaration as ASCII and then uses the declared encoding or UTF-8. UTF-16 and UTF-32 need a BOM or an explicit transport encoding. Malformed input in the chosen encoding is an error, and so is an encoding name that is not a letter followed by letters, digits, `.`, `_` and `-` (XML 1.0 §4.3.3).

**Version.** The reader accepts `version="1.0"` and any other `1.x`, such as `1.1`, which it reads as XML 1.0, as XML 1.0 Fifth Edition requires (§2.8). Other versions are errors.

**Document model.** The document becomes an object with exactly one key, the root element. Every element becomes a key with the element's namespace and its attributes (in document order, values as strings; `xmlns` declarations are not attributes). The value of an element is:

- an object of its child elements, in document order with repeated names kept, if it has child elements. Non-blank text between children becomes `__text` entries (mixed content);
- otherwise its text, always a String, never a number;
- null, under the default `nullValueOn="blank"`, when that text is empty or whitespace only (`<b/>`, `<b>  </b>`).

Text has entities and character references expanded and line ends normalized. Under `nullValueOn="blank"`, a whitespace-only run between markup is kept only next to non-blank character data, so indentation between child elements is dropped; under `"empty"` it is kept as `__text` entries. Text containing a CDATA section carries the metadata `{cdata: true}`.

`xml:space="preserve"` keeps whitespace, including whitespace between elements. Descendants inherit this setting until `xml:space="default"` restores the reader's policy. Any other value is an error. Comments and processing instructions do not appear in the value.

```xml
<r xmlns="urn:d" xmlns:p="urn:p" id="7">
  <p:a p:k="v">1.50</p:a>
  <b/>
  <c>text <i>in</i> tail</c>
  <d><![CDATA[<x>]]></d>
</r>
```

read and written with `output application/lina` gives (schema suffix omitted):

```lina
do {
  ns ns0 urn:d
  ---
  {
    ns0#r @(id: "7"): do {
      ns p urn:p
      ---
      {
        p#a @(p#k: "v"): "1.50",
        ns0#b: null,
        ns0#c: {
          "__text": "text ",
          ns0#i: "in",
          "__text": " tail"
        },
        ns0#d: "<x>" as String {cdata: true}
      }
    }
  }
}
```

Unprefixed elements are in the declared default namespace, or in the empty namespace when there is none; unprefixed attributes have no namespace. The reserved namespaces cannot be bound otherwise (Namespaces in XML 1.0 §3): `http://www.w3.org/XML/1998/namespace` only to `xml`, `http://www.w3.org/2000/xmlns/` to no prefix, and neither as the default namespace.

**`xsi:nil`.** An `xsi:nil` attribute (XML Schema instance namespace) is removed from the attributes; when its value is `true` in any case, the element is null, and text or a comment before its first child is an error.

**DTD.** A document type declaration is always checked for well-formedness and reported as the `docType` metadata of the document (`rootName`, `publicId`, `systemId`, and `internalSubset` when not blank). The internal subset is checked in full whether or not `supportDtd` applies it: the grammar of every declaration (`ELEMENT` with its content model, `ATTLIST`, `ENTITY`, `NOTATION`), comments and processing instructions, names (entity names, notation names and processing instruction targets have no colon, Namespaces in XML 1.0 §7), the characters of public identifiers, and the rules for parameter entities: a reference to one may stand between declarations, never inside one. A document whose DTD is malformed is refused either way. Lina does not validate documents against the DTD.

Only with `supportDtd=true` are internal general entities (the first declaration wins), internal parameter entities holding complete declarations, and `ATTLIST` defaults and `#FIXED` values applied. External DTDs (with `supportDtd=true`) and references to external or unparsed entities are errors; nothing is ever fetched. Without `supportDtd`, a reference to an external parameter entity, and to an undeclared one once the DTD has an external part that could declare it, is skipped. A reference to a general entity the DTD does not declare is an error with `supportDtd=true` too, as it is without it: Lina has no replacement text to put in its place. Without `supportDtd`, the message says whether the internal subset declares the entity ("the entity `&foo;` is declared in the DTD, but the DTD is not applied: set `supportDtd=true` to use it") or not ("the entity `&foo;` is not declared"). Each entity expansion, nested ones and parameter entities included, counts against `maxEntityCount` (default 1,000,000), so entity bombs fail early ("the document expands more than 1000000 entity references, the limit set by `maxEntityCount`"). The replacement text of each expansion adds its bytes to a total that `maxEntitySize` bounds (64 MiB by default), so a few thousand references to one large entity, which `maxEntityCount` allows, fail early too ("the document's entity expansions add more than 67108864 bytes, the limit set by `maxEntitySize`"), and reading stays linear in the input.

**Errors.** Malformed XML, an empty document, a second root, duplicate attributes, more than 1000 nested elements, more than 1000 attributes on an element, and an attribute longer than `maxAttributeSize` are errors.

### 5.3.3 Writing values as XML <a id="formats.xml.mapping"></a>

The root value MUST be an object with exactly one key (after null entries are dropped under `skipNullOn="everywhere"`); a second key is an error ("cannot write a second root element `<b>`: an XML document has one root"), a non-object root an error. Each object entry becomes an element named by the key, with the key's namespace and attributes. By value:

| Value | Written as |
| --- | --- |
| object | child elements; `{}` is an empty element |
| array | one element per item, each with the key's attributes; `[]` is one empty element; an array item that is an array is an error ("cannot write an Array as XML text") |
| null, `""` | an empty element; with `writeNilOnNull=true` null gets `xsi:nil="true"` and the `xsi` namespace declaration |
| string with `{cdata: true}` | a CDATA section |
| binary | base64 text with `xsi:type="xsd:base64Binary"` (declaring `xsd` and `xsi`) |
| other scalar | its Lina text (`1E+30`, `2020-01-02`) |

An attribute value that is a Binary is written as Base64 text, like element content. A null attribute value is written as `"null"` unless `skipNullOn` is `"attributes"` or `"everywhere"`. An entry named `__text` (without namespace) writes its value as content of the enclosing element: text for scalars, children for objects, each item for arrays; an empty `__text` value is written as an element named `__text`. Under `defaultNamespace`, `__text` is an ordinary element.

When the root value has `docType` metadata, a `<!DOCTYPE …>` line follows the declaration.

### 5.3.4 Writer layout and escaping <a id="formats.xml.writer"></a>

- The declaration is `<?xml version='1.0' encoding='UTF-8'?>` with single quotes, followed by a newline, with `indent=false` too (`<?xml version='1.0' encoding='UTF-8'?>\n<a><b>1</b></a>`). There is no trailing newline after the root.
- With `indent`, every element starts on a new line, indented two spaces per level; an end tag goes on its own line only when the element's last content was a child element. An element with mixed content (a `__text` entry next to child elements) is written without any indentation inside it, since indentation would add text to it: `<p>a <b>x</b> z</p>`.
- Text and attribute values escape by one rule, whatever the encoding: `&` and `<` always; `>` everywhere with `escapeGT=true`, and otherwise in text at its start or after `]` (so `]]>` never appears); U+007F to U+009F and every character the output encoding cannot represent as character references (`&#x85;`, `&#x141;`).
- Attribute values also escape `"`, tab, newline and `\r`, which a reader would turn into spaces. Text escapes `\r` too, since a reader turns a raw `\r` (or `\r\n`) in text into a line feed; `escapeCR=false` writes it raw, for consumers that need raw line ends and accept that they read back as line feeds.
- Namespaces are declared on the first element that needs them, reusing the most recent prefix bound to the URI; unprefixed keys in a default namespace declare `xmlns`, and a key without namespace inside a default namespace gets `xmlns=""`. An attribute `xmlns:p` (without namespace) is written as given and binds `p` for its element and the descendants.

Lina never writes malformed XML, nor XML that is not namespace-correct. Names that are not XML names (a key or attribute without a namespace must be an `NCName` or `prefix:local`; a namespaced one must be an `NCName`) are errors that give the data path of the key (`.user."a b"`, `.r.@"a b"`). A `prefix:local` name without a namespace MUST use a bound prefix: one the writer declared for an enclosing element, `xml`, or one an `xmlns:prefix` attribute binds; otherwise it is an error ("cannot write `soap:Envelope` as an XML element: the prefix `soap` is not bound to a namespace; …"). Duplicate attributes (possible in some namespace corner cases), U+FFFE and U+FFFF, and characters XML does not allow or the encoding lacks inside CDATA are errors.

<!-- test -->
```lina
output application/xml
---
{root: {n: null, arr: [1, 2], t: "a<b>c & \"q\"", a @(x: null): 3}}
```

```xml
<?xml version='1.0' encoding='UTF-8'?>
<root>
  <n/>
  <arr>1</arr>
  <arr>2</arr>
  <t>a&lt;b>c &amp; "q"</t>
  <a x="null">3</a>
</root>
```

## 5.4 CSV <a id="formats.csv"></a>

MIME type `application/csv`, alias `text/csv`, any `*/csv`.

### 5.4.1 Properties <a id="formats.csv.properties"></a>

| Side | Property | Type | Default | Meaning |
| --- | --- | --- | --- | --- |
| both | `separator` | String | `","` | One character. An empty value or line break is an error. |
| both | `quote` | String | `"\""` | One character. An empty value turns quoting off. |
| both | `escape` | String | none | Escape character for backslash-escaped files (`escape="\\"`). One character or an empty value to turn escaping off. |
| both | `header` | Boolean | `true` | Reader: the first record names the columns. Writer: write a header line. |
| reader | `headerLineNumber` | Number | `0` | 1-based physical line of the header; values below 1 change nothing; fractions truncate. |
| reader | `bodyStartLineNumber` | Number | `0` | Physical line where records start. |
| reader | `ignoreEmptyLine` | Boolean | `true` | Skip lines made only of characters up to U+0020 (an empty line, or one of spaces and control characters). A quoted or escaped character makes a line a record: `""` is a record of one empty field. |
| reader | `encoding` | String | `UTF-8` | Input charset; a byte order mark that fits it wins ([5.4.2](#formats.csv.reader)). |
| reader | `streaming` | Boolean | `false` | On the command line, requests streaming ([5.1.9](#formats.common.streaming)). |
| writer | `quoteHeader` | Boolean | `false` | Quote every header name. |
| writer | `quoteValues` | Boolean | `false` | Wrap every value in the quote character. |
| writer | `lineSeparator` | String | `"\n"` | LF (`"\n"`), CRLF (`"\r\n"`) or CR (`"\r"`), written after every line including the last. |
| writer | `encoding` | String | `UTF-8` | Output charset. |
| writer | `deferred` | Boolean | `false` | On the command line, requests streaming ([5.1.9](#formats.common.streaming)). |
| reader | `rejectDuplicateHeaders` | Boolean | `false` | A header that names a column twice is an `LR007` error ("the header `id` appears in both column 1 and column 3, and `rejectDuplicateHeaders` is true", data path `payload[0].id`) instead of objects with the key twice. |
| reader | `maxFilledFields` | Number | 1,000,000 or 4 per byte read | The most empty fields short rows get in all ([5.4.2](#formats.csv.reader)); `-1` for no limit. Other values below 0 and fractions are errors. |
| writer | `neutralizeFormulas` | Boolean | `false` | A String value or header name that starts with `=`, `+`, `-`, `@`, a tab or a carriage return is written with a leading `'`, so spreadsheets show it as text instead of running it as a formula (CSV injection). Numbers are written as they are. |

### 5.4.2 Reader <a id="formats.csv.reader"></a>

The input is decoded in `encoding` (default UTF-8). A leading BOM that fits `encoding` ([5.1.6](#formats.common.encodings)) is dropped and chooses the encoding, so a UTF-16 file reads without a property. Input that is not valid in the encoding is an error at its byte offset ("the input is not valid UTF-8 (offset 4)"). The result is an array with one object per record. Every value is a String exactly as written: no type guessing, leading zeros and surrounding spaces kept.

- A record ends at `\n`, `\r` or `\r\n` outside quotes, or at the end of the input. A line break at the very end starts no further record.
- The quote, escape and separator characters MUST differ, and none may be a line break; otherwise reading and writing fail.
- Unquoted fields: a quote character inside is literal. By default there is no escape character (RFC 4180), so a backslash is an ordinary character. With an `escape` character, it makes the next character literal when that is the separator, the quote, the escape itself, `\n` or `\r`; before anything else it stays.
- Quoted fields run to the closing quote, keeping separators and line breaks. A doubled quote inside is one quote. With an `escape` character, the escape before the quote or before itself also stands for that character. Text after the closing quote, up to the next separator or line break, is kept after the quoted text (`"a"b` is `ab`). The end of the input inside a quoted field is an error ("the quoted field that starts on line 3 is not closed: the input ends inside it").
- Characters up to U+0020 before an opening quote are dropped. CSV padding is these characters, not whitespace as strings define it ([4.8](dynamic.md#dyn.strings)): they are part of the file's layout, while any other character in a field, a Unicode space included, is data and kept as written.
- Keys come from the header record; duplicate and empty names are kept. Every row has a key for every column of the header: a shorter row gets the missing fields as empty strings, since CSV cannot tell a missing field from an empty one, so a file read and written again keeps its columns. The empty fields added in all may be at most 1,000,000 or 4 per byte of the input read so far (counted in UTF-8), whichever is more: real files fill far fewer, so a file whose rows all lack their last field reads at any length, while a wide header over many short rows, which fills hundreds of fields per byte, fails early instead of reading in time and memory quadratic in the input ("short records are filled with more than 1000000 empty fields, the most 6230 bytes of input allow (1000000, or 4 per byte); set `maxFilledFields` to a higher limit, or to -1 for no limit", at the row that passes the limit). `maxFilledFields=n` sets the limit to n instead ("short records are filled with more than 2 empty fields, the limit set by `maxFilledFields`; set it higher, or to -1 for no limit"), and `-1` removes it. Fields beyond the header are named `column_<index>` (0-based). With `header=false` every field is named `column_<index>`, and the first row's fields are the columns that shorter rows are filled up to.

```text
id,name,name,
007, Ann ,"x,y",extra,more

2,"say ""hi""",b
3
```

```json
[{"id":"007","name":" Ann ","name":"x,y","":"extra","column_4":"more"},{"id":"2","name":"say \"hi\"","name":"b","":""},{"id":"3","name":"","name":"","":""}]
```

Line numbers count physical lines from 1, each ended by `\n`, `\r` or `\r\n`, before CSV parsing: a quoted line break counts, and so do blank lines `ignoreEmptyLine` skips. `headerLineNumber=n` skips `n - 1` lines before the header; records then start on line `bodyStartLineNumber=m`, or right after the header when the header ends past line `m - 1` (`" \r\nx,y\r\n\r\n1,2"` with `bodyStartLineNumber=4` reads `[{x: "1", y: "2"}]`). Without a header, `headerLineNumber` only skips lines.

### 5.4.3 Writer <a id="formats.csv.writer"></a>

The root MUST be an array of objects, or one object (a single record); an empty array writes nothing, and an empty object writes an empty line for its header and one for its record (one line with `header=false`). Other roots are errors ("cannot write a Number as CSV: expected an Array of Objects or an Object").

- The columns are the keys (local names) of the first record, in order; a key the record has twice is two columns. The header writes them, quoted and escaped as values are; `quoteHeader=true` quotes every name. The first record decides the columns so that a streamed output equals the whole one.
- Every record writes its values in the columns, matched by key, never by position: the n-th occurrence of a key goes in the n-th column of that name, a column the record has no key for is an empty field (`""` with `quoteValues`), and a key that is not a column MUST be an error ("the record has the key `c`, which is not a column; the columns come from the first record: `a`, `b`", data path `[1].c`).
- By default (RFC 4180) a value is quoted when it holds the separator, the quote, `\n` or `\r`, and a quote inside it is doubled. With `quoteValues=true` every value, empty and null included, is quoted. With an `escape` character (other than the quote), values are not quoted for their content: the escape is put before every separator, quote, escape character, `\n` and `\r`; inside a field quoted by `quoteValues` or `quoteHeader`, only quotes and escape characters get the escape. Without a quote and an escape character, a value holding the separator or a line break is an error.
- The first field of the output (the first header name, or with `header=false` the first record's first value) is quoted when it starts with U+FEFF, since the reader drops a leading U+FEFF as a BOM ([5.4.2](#formats.csv.reader)). Without a `quote` character such a field is an error ("cannot write `\u{feff}a` as the first CSV field: it starts with U+FEFF, …").
- With a single column, a field made only of characters up to U+0020, an empty one and null included, is quoted (`""`), since the reader skips a line of such characters (`ignoreEmptyLine`); without a `quote` character it is an error.
- The output reads back with the reader and the same `separator`, `quote` and `escape`.
- Null is an empty field; other scalars use their `as String` text (numbers canonically, temporal values in their `format` metadata), and a Binary its Base64 text (hexadecimal with `base: "16"`), as in JSON. Arrays, objects, ranges and functions are errors ("cannot write an Array as a CSV field").

<!-- test -->
```lina
output application/csv
---
[{a: "x,y", b: "q\"z", c: null, d: 1.50}, {b: 2, a: 1}]
```

```text
a,b,c,d
"x,y","q""z",,1.5
1,2,,
```

## 5.5 YAML <a id="formats.yaml"></a>

MIME type `application/yaml`, aliases `text/yaml`, `application/x-yaml`, `text/x-yaml`. Other `*/yaml` types are unknown.

### 5.5.1 Properties <a id="formats.yaml.properties"></a>

| Side | Property | Type | Default | Meaning |
| --- | --- | --- | --- | --- |
| reader | `maxEntityCount` | Number | `1000000` | The most nodes alias expansions may add to a document; `-1` for no limit. Other values below 0 and fractions are errors. |
| writer | `writeDeclaration` | Boolean | `true` | Start with `%YAML 1.2\n---\n`. |
| writer | `skipNullOn` | String | | `"arrays"`, `"objects"` or `"everywhere"`, as for JSON. |
| writer | `encoding` | String | `UTF-8` | Output charset. |

### 5.5.2 Reader <a id="formats.yaml.reader"></a>

The input MUST be UTF-8. One BOM is skipped and a second is an error. Lina reads documents marked `%YAML 1.1`, `%YAML 1.2` or a higher 1.x minor version with the YAML 1.2 rules. For example, `yes` is a String in all three. Version 1.0 and other major versions are errors. See [YAML 1.2.2, section 6.8.1](https://yaml.org/spec/1.2.2/#681-yaml-directives). A stream with one document reads as that document; with several, as an array of them with the metadata `documents: true`. An empty stream, or one with only comments and `...` document end markers, is null.

Untagged plain scalars are typed:

| Scalar | Value |
| --- | --- |
| empty, `~`, `null`, `Null`, `NULL` | null |
| `true` and `false` in any letter case (`TRUE`, `tRuE`) | Boolean (`yes`, `no`, `on`, `off` are strings) |
| `[-+]?[0-9]+` | integer (leading zeros allowed: `007` is `7`) |
| `0x[0-9a-fA-F]+`, `0o[0-7]+` | integer of any size (`0x80000000` is `2147483648`); other spellings such as `0X1F`, `0x-1` and `0b101` are strings |
| `[-+]?(\.[0-9]+\|[0-9]+(\.[0-9]*)?)([eE][-+]?[0-9]+)?` | number, keeping the lexeme's scale (`+1.5`, `.5`, `1.50`) |
| `[-+]?(.inf\|.Inf\|.INF)`, `.nan`, `.NaN`, `.NAN` | an `LR007` error: Lina numbers have no infinity or NaN, and the value is never replaced by null |
| anything else, including dates such as `2020-01-01` | String |

These are the scalars of YAML 1.2's core schema, with booleans in any letter case. Quoted and block scalars are strings; `'it''s'` reads as `it's`. The tags `!!str`, `!!int` and `!!float` (decimal, `0x` and `0o` numbers; `.inf` and `.nan` are errors), `!!bool`, `!!null`, `!!timestamp` (validated, kept as a string) and `!` are interpreted; every other tag is ignored. A `%TAG !!` directive that points `!!` away from `tag:yaml.org,2002:` makes `!!int` and the others custom tags, ignored like the rest (`!!int 1 - 3` is then the string `"1 - 3"`).

Mapping keys are the scalar's text (`1: x` has key `"1"`), also when an alias names the scalar (`*k : x`); collections as keys, and aliases that name collections, are an error; duplicate keys are an error ("duplicate key `a`"). A plain, untagged `<<` key is a merge key: its value MUST be a mapping or a sequence of mappings (usually aliases), whose entries are added to the enclosing mapping at the place of the `<<` entry, except keys the mapping has itself or an earlier merged mapping gave (`x: {<<: *base, b: 9}` keeps its own `b`). Any other value is an error. A quoted `"<<"` is an ordinary key. Aliases expand to the anchored value of the same document; anchors may be reused freely. Each expansion adds the number of nodes of the anchored value, its own aliases expanded, to a count limited by `maxEntityCount` (default 1,000,000), so alias bombs fail early ("aliases expand to more than 1000000 nodes, the limit set by `maxEntityCount`"). Nesting is limited to depth 1000, where block collections count 1, flow sequences 2, flow mappings 2 inside block sequences and 1 elsewhere; deeper nesting fails with the message of [5.1.8](#formats.common.limits) at any depth. Numbers have the bounds of [4.6.3](dynamic.md#dyn.numbers.overflow): a plain or `!!int`/`!!float` scalar beyond them, decimal, hexadecimal or octal, is an `LR007` error. Inside a block collection, every line of a flow collection after its first MUST be indented more than the block collection's entries (blank and comment-only lines excepted), as YAML 1.2 requires; otherwise it is an `LR007` error.

### 5.5.3 Writer <a id="formats.yaml.writer"></a>

- Entries of a collection start at its indentation. A scalar follows on the entry's line (`key: value`, `- value`), and so does an empty collection (`{}`, `[]`). Scalars without a YAML type of their own (dates, periods, regexes, …) are written as their text, and a Binary as Base64 text (hexadecimal with `base: "16"`), as in JSON. A non-empty collection under a key starts on the next line, two spaces deeper; one in an array starts on the dash's line (`- a: 1`, `- - 1`), with its other entries two spaces deeper.
- Strings are written so that a YAML 1.2 reader, and a YAML 1.1 reader too, reads them back as the same string: plain when they can be, double-quoted otherwise, and literal block scalars (`|-`, or `|` when the string ends with a line break) when they contain line breaks and nothing that needs escaping. A single-line string is double-quoted when it
  - is empty, or reads as null, a boolean or a number in plain form ([5.5.2](#formats.yaml.reader)): `"true"`, `"~"`, `"1e3"`, `".nan"`;
  - reads as something other than a string under YAML 1.1, which many readers still follow: a 1.1 Boolean (`"yes"`, `"NO"`, `"on"`, `"Off"`, `"y"`, `"N"`), a number with `_` (`"1_000"`), a binary or base-60 number (`"0b101"`, `"12:30"`), `"="`, or a timestamp (`"2024-01-01"`), except that the text of a Date or date-time value stays plain, as a 1.1 reader takes it for the same date;
  - is `<<`, a merge key in plain form;
  - starts with a document marker, `---` or `...` alone or before a space or tab (`"---"`, `"... x"`);
  - starts with an indicator (`#`, `&`, `*`, `!`, `|`, `>`, `'`, `"`, `%`, `@`, `` ` ``, `[`, `]`, `{`, `}`, `,`), or with `-`, `?` or `:` alone or before a space (`"-"`, `"?"`, `":"`, `"- x"`);
  - starts or ends with a space, or holds a tab;
  - holds `:` before a space or at its end (`"a: b"`, `"a:"`), or `#` after a space (`"a #b"`).

  Characters next to `:`, `#`, `-` and `?` count as a space when they are any Unicode space separator (U+00A0 too). A string with line breaks is double-quoted instead of a literal block when its first non-empty line starts with a space or a tab, which would change the block's indentation, when it ends with more than one line break, or when it holds only tabs and line breaks after an optional indicator.
- A mapping MUST NOT have a key twice, as YAML requires and the reader checks ([5.5.2](#formats.yaml.reader)): an object with a repeated key, such as repeated XML elements, is an error ("cannot write the key `order` twice in a YAML mapping: …"). Collect the values into an array instead (`{order: payload.orders.*order}`).
- Keys are written by the same rules, except that a key is never a block scalar: a key with a line break is double-quoted (`"a\nb": 1`). A key whose written form is longer than 1024 characters, the limit YAML sets for implicit keys, is an explicit key: `? key` on one line and `: value` on the next, at the same indentation.
- Printable characters are written as they are, in any script and outside the Basic Multilingual Plane too (`é`, `😀`). Only control characters (but tab and line feed), DEL, U+0080 to U+009F, U+2028, U+2029, U+FEFF, U+FFFE and U+FFFF, and characters the output `encoding` cannot represent, are escaped, as `\xXX`, `\uXXXX` or `\UXXXXXXXX` in a double-quoted string.
- Several documents (a value with `documents: true` metadata) are written as a stream separated by `---`.
- There is never a trailing newline, except the one a `|` block scalar ends with.

<!-- test -->
```lina
output application/yaml
---
{s: "true", n: null, e: [], d: |2020-01-01|, arr: [{a: 1, b: 2}], ml: "x\ny"}
```

```yaml
%YAML 1.2
---
s: "true"
"n": null
e: []
d: 2020-01-01
arr:
  - a: 1
    b: 2
ml: |-
  x
  y
```

<!-- test -->
```lina
output application/yaml writeDeclaration=false
---
{"a\nb": "?", "--- x": "- y", k: ":", l: "a #b"}
```

```yaml
"a\nb": "?"
"--- x": "- y"
k: ":"
l: "a #b"
```

## 5.6 Plain text <a id="formats.text"></a>

MIME type `text/plain`, id `text`. Other `*/plain` types are unknown.

### 5.6.1 Properties <a id="formats.text.properties"></a>

| Side | Property | Type | Default | Meaning |
| --- | --- | --- | --- | --- |
| reader | `encoding` | String | `UTF-8` | Input charset; a byte order mark that fits it wins. |
| writer | `encoding` | String | `UTF-8` | Output charset. |

### 5.6.2 Reader <a id="formats.text.reader"></a>

The input becomes one String: the bytes decoded in `encoding` (default UTF-8). A leading BOM that fits `encoding` ([5.1.6](#formats.common.encodings)) is dropped and chooses the encoding. Input that is not valid in the encoding is an error at its byte offset ("the input is not valid UTF-8 (offset 3)"); nothing is dropped or replaced.

### 5.6.3 Writer <a id="formats.text.writer"></a>

Scalars are written as their `as String` text (temporal values in their `format` metadata; a zone with offset zero as `Z`), regexes as their source, null as nothing (zero bytes). A binary is written as its bytes, which MUST be valid UTF-8 text ([5.1.6](#formats.common.encodings)), or as base64 or upper-case hex when its metadata has `base: "64"` or `base: "16"`. Arrays, objects, ranges and functions are errors ("cannot write an Array as text"). A character the output `encoding` cannot represent is an error.

## 5.7 Binary <a id="formats.binary"></a>

MIME type `application/octet-stream`, alias `application/x-binary`, id `binary`.

### 5.7.1 Properties <a id="formats.binary.properties"></a>

| Side | Property | Type | Default | Meaning |
| --- | --- | --- | --- | --- |
| reader | (none) | | | |
| writer | (none) | | | |

### 5.7.2 Reader and writer <a id="formats.binary.mapping"></a>

The reader returns the input bytes unchanged as one Binary. The writer writes a Binary as its bytes and a String as its UTF-8 bytes. Every other value, a Number included, is an error ("cannot convert Number `300` to Binary").

## 5.8 URL-encoded forms <a id="formats.urlencoded"></a>

MIME type `application/x-www-form-urlencoded`, id `urlencoded`.

### 5.8.1 Properties <a id="formats.urlencoded.properties"></a>

| Side | Property | Type | Default | Meaning |
| --- | --- | --- | --- | --- |
| reader | `encoding` | String | `UTF-8` | Charset of the bytes behind `%XX` escapes. |
| writer | `encoding` | String | `UTF-8` | Charset of the bytes behind `%XX` escapes. |

`encoding` never changes the form text, which is ASCII on output: the escapes of `é` are `%C3%A9` in UTF-8, `%E9` in ISO-8859-1 and `%00%E9` in UTF-16. `UTF-16` means big endian without a BOM here, as UTF-16 without a BOM is read ([5.1.6](#formats.common.encodings)), so a run of escapes never starts with `%FE%FF`; `%FE%FF` stands for U+FEFF.

### 5.8.2 Reader <a id="formats.urlencoded.reader"></a>

The input MUST be UTF-8; one leading BOM is skipped. It is split at `&`, and empty pieces (from `&&`, or a leading or trailing `&`) are skipped. Each piece splits at its first `=` into key and value; a piece without `=` has a null value, and `k=` has the value `""`. In keys and values `+` is a space and each run of `%XX` escapes is decoded in `encoding` (UTF-8 by default). A `%` without two hexadecimal digits after it, and escaped bytes that are not valid in the charset (`%e9` in UTF-8), are errors that give their byte offset ("invalid escape: the escaped bytes are not UTF-8 (offset 6)"). Repeated keys stay repeated, in order. The result is an object of strings and nulls.

`a=1&b=x+y%20z&a=2&flag&&e=` reads as `{"a":"1","b":"x y z","a":"2","flag":null,"e":""}`: the empty piece between `&&` is skipped.

### 5.8.3 Writer <a id="formats.urlencoded.writer"></a>

The value MUST be an object. Each entry becomes `key=value`, joined by `&`; a null value writes the key alone; an array writes one pair per item; objects and nested arrays are errors; a Binary value is its Base64 text (hexadecimal with `base: "16"`). In keys and values ASCII letters, digits and `.-*_` stay, a space becomes `+`, and every other character becomes `%XX` escapes (upper-case hex) of its bytes in `encoding`; a character the charset cannot represent is an error. The output is the bytes of this ASCII text, whatever `encoding` is.

<!-- test -->
```lina
output application/x-www-form-urlencoded
---
{a: "x y&é", b: null, c: [1, 2]}
```

```text
a=x+y%26%C3%A9&b&c=1&c=2
```

## 5.9 Java properties <a id="formats.properties"></a>

MIME type `text/x-java-properties`, aliases `application/x-java-properties`, `text/properties`, any `*/x-java-properties`, id `properties`.

### 5.9.1 Properties <a id="formats.properties.properties"></a>

| Side | Property | Type | Default | Meaning |
| --- | --- | --- | --- | --- |
| reader | (none) | | | |
| writer | `encoding` | String | `UTF-8` | Output charset. |

### 5.9.2 Reader <a id="formats.properties.reader"></a>

The input MUST be UTF-8; one leading BOM is skipped, and malformed input is an error. It is parsed by the rules of the Java properties format: `#` and `!` start comment lines; a key ends at the first unescaped `=`, `:` or whitespace; a backslash at the end of a line continues it on the next, whose leading whitespace is dropped; `\uXXXX`, `\t`, `\n`, `\r` and `\f` are escapes (two `\u` escapes forming a surrogate pair are one character; a lone surrogate is an error) and any other escaped character stands for itself. All values are strings; a repeated key keeps its last value.

Keys come out in the order of the file; a repeated key keeps the place of its first occurrence.

### 5.9.3 Writer <a id="formats.properties.writer"></a>

The value MUST be an object of scalars (nested objects are errors). The output is one `key=value` line per key, in the object's order, the last value winning for repeated keys, each ended by `\n`, and nothing else: no comment, so the same value always gives the same bytes. A Binary value is written as Base64 text (hexadecimal with `base: "16"`). `=`, `:`, `#`, `!`, `\`, tab, line breaks, form feed and space in keys, and a leading space in values, are escaped with a backslash; other characters are written as they are, except characters the output `encoding` cannot represent, which are written as `\uXXXX` escapes (a surrogate pair above U+FFFF) and read back as the same characters. A U+FEFF that starts the first key is written `\ufeff`, since the reader skips a leading U+FEFF as a BOM.

## 5.10 Multipart <a id="formats.multipart"></a>

MIME type `multipart/form-data`, aliases `multipart/mixed`, `multipart/related`, `multipart/alternative`, and any other `multipart/*`.

The value of a multipart body is `{preamble?: String, parts: {name: {headers: {…}, content: …}, …}}`.

### 5.10.1 Properties <a id="formats.multipart.properties"></a>

| Side | Property | Type | Default | Meaning |
| --- | --- | --- | --- | --- |
| reader | `boundary` | String | | The boundary. Without it, the boundary of the first boundary line, a line that starts with `--`. |
| reader | `defaultContentType` | String | `application/octet-stream` | Type of parts without a `Content-Type` header. |
| writer | `boundary` | String | random | The boundary: 1 to 70 characters from RFC 2046's set (letters, digits, space and `'()+_,-./:=?`), not ending in a space. Without it one is generated that occurs in no part. |

### 5.10.2 Reader <a id="formats.multipart.reader"></a>

- Boundary lines are those of RFC 2046: `--` and the boundary at the start of the input or right after a CRLF, then optional spaces and tabs, then CRLF; the closing boundary line has `--` after the boundary and may end the input instead of a CRLF. Any other line, such as `--B` after a bare LF, is content. Header lines may end in CRLF, LF or CR.
- Non-blank lines before the first boundary line form `preamble`, each stripped of trailing whitespace and ended by `\n`; text after the closing boundary is dropped.
- A part runs until the CRLF before the next boundary line. A body without a closing boundary line, or that ends inside a part's headers, is an error ("the multipart body has no closing boundary: part 1 runs to the end of the input without a line `--B--`").
- A part is named by the `name` parameter of its Content-Disposition header (header names match in any case), or `part<index>`.
- Headers keep their order, case and repetitions. A header named exactly `Content-Disposition` becomes an object of its non-empty parameters followed by `subtype` (`form-data`). A parameter value is a token or a quoted string, in which `\` quotes the next character (RFC 2045): `name="a\"b"` is `a"b`, and a `;` inside quotes is part of the value.
- The content is read with the reader for its `Content-Type` (JSON, XML, CSV, YAML, text, URL-encoded, properties, `application/lina`, nested multipart), with the type's parameters as reader properties when that reader has them and `charset` used for decoding; other types give a Binary. The content carries the metadata `raw` (its bytes), `encoding` (the charset, when given), `mediaType` (the header value) and `mimeType` (the bare type).

### 5.10.3 Writer <a id="formats.multipart.writer"></a>

- Parts without `content` are skipped; no remaining part is an error.
- Each part is written as `--boundary`, its headers, an empty line and its content, with CRLF line breaks; the body ends with `--boundary--` and CRLF.
- The boundary MUST NOT occur in the body: when a part's headers or content hold a line that starts with `--` and the `boundary` property, writing fails ("the boundary `B` occurs in the part `t`, so the body would not read back; …"); a generated boundary is chosen to occur in no part. The same holds for a line of the `preamble` ("the boundary `B` occurs in the preamble, …").
- For `form-data`, a `Content-Disposition: form-data; name="<part key>"` header is added when the part has none; a `name` given in an existing Content-Disposition wins over the key.
- Headers are written exactly as the part gives them: in their order, with their case and repetitions. A generated `Content-Disposition` (for `form-data`) or `Content-ID` (for `multipart/related`) follows them. A `Content-Disposition` object is written as `form-data` in a `form-data` body (RFC 7578) and as its `subtype` (default `inline`) in others, then its parameters, each value a quoted string with `\` before `"` and `\`. A header name with a space, colon or control character, and a header value with a line break, which would end the header (also in a part key that becomes a generated `name`), are errors.
- A `Content-Type` selects the writer for the content, its parameters becoming writer properties (XML and YAML parts never get a declaration). Without one, or for other types, the content is written as a Binary. Content read from a multipart body (with `raw` metadata) is written back unchanged.

```lina
output multipart/form-data boundary="B"
---
{parts: {p1: {headers: {"Content-Type": "application/json"}, content: {a: 1}},
         p2: {headers: {}, content: "txt"}}}
```

```text
--B\r\n
Content-Type: application/json\r\n
Content-Disposition: form-data; name="p1"\r\n
\r\n
{\n  "a": 1\n}\r\n
--B\r\n
Content-Disposition: form-data; name="p2"\r\n
\r\n
txt\r\n
--B--\r\n
```

## 5.11 Lina literals <a id="formats.lina"></a>

MIME type `application/lina`, id `lina`, file extension `.lina`. Values in Lina's own literal syntax.

### 5.11.1 Properties <a id="formats.lina.properties"></a>

The reader takes no properties.

| Side | Property | Type | Default | Meaning |
| --- | --- | --- | --- | --- |
| writer | `indent` | String | two spaces | Text of one indentation level, only spaces and tabs (other text is an error, as it would not read back); `""` writes everything on one line. |
| writer | `ignoreSchema` | Boolean | `false` | Omit the `as Type {…}` metadata suffixes. |
| writer | `maxCollectionSize` | Number | no limit | Write at most that many members of each object and array; negative means no limit. |

### 5.11.2 Writer <a id="formats.lina.writer"></a>

The output is UTF-8 Lina syntax:

- Objects and arrays put each member on its own line, indented by `indent` per level, with `,` ending each member's line but the last. Empty collections are `{}` and `[]`.
- Keys are bare when they are ASCII identifiers starting with a letter and not reserved words (`"if"` is quoted). Strings use double quotes and escape `"`, `\`, `$`, the usual control escapes, and other control and some format characters as `\uXXXX`.
- Namespaced keys are written `prefix#name`; namespaces that an object's keys use and no enclosing object declared are declared in a `do { ns prefix uri --- {…} }` block around it. Namespaces are identified by URI; a prefix already used in the block gets a number appended, an empty prefix becomes `ns0`. For a script output with declared namespaces, a `%lina 0.1` header with the script's `ns` lines (in source order) and `---` comes first, one per line, and those prefixes are used.
- Metadata follows a value as `as Type {key: value, …}` unless `ignoreSchema=true`. Binaries are written as `"<base64>" as Binary {base: "64"}`, or in upper-case hexadecimal with `base: "16"` when their metadata says so, their other metadata following `base` in the same schema object (`"eA==" as Binary {base: "64", raw: …}`). Ranges are written as `1 to 3` (`(1 to 3) as Range {…}` with metadata), URIs as `"…" as Uri`, regexes with every `/` as `\/`. Types are written by name (`{t: Number}`), which the reader reads as the same type ([5.11.3](#formats.lina.reader)); a type that is not one of the built-in types a bare name denotes (`Array<Number>`, a union, a declared type) has no literal form and is an error ("cannot write the type `Array` as Lina: …").
- Every output MUST read back to an equal value. A Function has no literal form: writing one is an error ("cannot write a Function as Lina: a function has no literal form"). With `maxCollectionSize`, a cut range is written as the array of its first items.

### 5.11.3 Reader <a id="formats.lina.reader"></a>

The input MUST be UTF-8 without a BOM. Surrogate escapes must form a pair. A lone surrogate in a literal or a quoted format property is an error. Lina reads only the literal subset its writer produces, so every writer output reads back to the same value: an optional header (`%lina 0.1`, `ns` lines, `---`); objects (bare, quoted and `prefix#name` keys, attributes `@(…)`, repeated keys); arrays; `do { ns … --- … }` blocks; strings (an unknown escape such as `\q` keeps its backslash; an unescaped `$` interpolation is an error); exact numbers; `true`, `false`, `null`; integer ranges `1 to 5`; regexes; type names; temporal literals between bars, including zone names such as `|Europe/Paris|`; `value as Type` with an optional schema object, which becomes the value's metadata; `value <~ {…}`; comments and parentheses. Any other expression (`{a: 1 + 2}`) is an error.

## 5.12 NDJSON <a id="formats.ndjson"></a>

MIME type `application/x-ndjson`, aliases `application/ndjson`, `application/jsonl`, `application/x-jsonlines`, id `ndjson`. 

### 5.12.1 Properties <a id="formats.ndjson.properties"></a>

| Side | Property | Type | Default | Meaning |
| --- | --- | --- | --- | --- |
| reader | `streaming` | Boolean | `false` | On the command line, requests streaming ([5.1.9](#formats.common.streaming)). |
| writer | `encoding` | String | `UTF-8` | Output charset. |
| writer | `skipNullOn` | String | | As for JSON; with `"arrays"` or `"everywhere"` null records are skipped too. |
| writer | `deferred` | Boolean | `false` | On the command line, requests streaming ([5.1.9](#formats.common.streaming)). |

### 5.12.2 Reader <a id="formats.ndjson.reader"></a>

The input MUST be UTF-8 (a malformed line is an error giving its line and column) and one leading BOM is dropped. It is split at `\n`; a trailing `\r` is removed from each line; blank lines are skipped. Every other line is read as one JSON document in strict mode ([5.2.2](#formats.json.reader)), and the result is an array of these values. An error reports the line number of the failing line. Numbers keep no source text.

### 5.12.3 Writer <a id="formats.ndjson.writer"></a>

Each item of an array is written as compact JSON, exactly as `output application/json indent=false` writes it, followed by `\n`; an empty array writes nothing. Any other value is written as a single line.

<!-- test -->
```lina
output application/x-ndjson
---
[{a: 1}, [1, 2], null]
```

```text
{"a":1}
[1,2]
null
```

## 5.13 Flat files <a id="formats.flatfile"></a>

MIME type `application/flatfile`, id `flatfile`. Flat files hold records of fixed layout: fixed-width text, and COBOL records with packed and binary numbers. The layout comes from a schema that the `schemaPath` property names ([5.1.10](#formats.common.resources)); reading or writing without one is an error ("the property `schemaPath` is required").

### 5.13.1 Properties <a id="formats.flatfile.properties"></a>

| Side | Property | Type | Default | Meaning |
| --- | --- | --- | --- | --- |
| both | `schemaPath` | String | | The schema: a YAML schema ([5.13.2](#formats.flatfile.schema)), or a COBOL copybook when the name ends in `.cpy`, `.cbl`, `.cob` or `.copybook` ([5.13.3](#formats.flatfile.copybook)). |
| both | `structureIdent` | String | the only structure | The structure records are read into or written from. |
| both | `segmentIdent` | String | | The one segment every record has; the others are ignored. |
| both | `encoding` | String | `UTF-8` | The charset of the text fields. Also `IBM037` (EBCDIC, US), `IBM01140` (IBM037 with the euro sign) and `IBM500` (EBCDIC, international). |
| both | `missingValues` | `none`, `spaces`, `zeroes`, `nulls` | `nulls` for copybooks, `spaces` otherwise | What a field without a value holds. |
| both | `truncateDependingOn` | Boolean | `false` | Whether an element with `dependsOn` takes only the space of its actual occurrences (true) or always that of its maximum (false). |
| both | `checkRequired` | Boolean | `false` | A missing value of an element with `usage: M` is an error. |
| reader | `recordParsing` | `strict`, `lenient`, `noTerminator`, `singleRecord` | `strict` | How records are delimited ([5.13.4](#formats.flatfile.reader)). |
| reader | `keepEmptyStrings` | Boolean | `false` | A missing String field reads as `""` instead of being left out. |
| reader | `streaming` | Boolean | `false` | On the command line, requests streaming ([5.1.9](#formats.common.streaming)). |
| writer | `recordTerminator` | `lf`, `cr`, `crlf`, `none` | `lf` | Written after every record, including the last. |
| writer | `trimValues` | Boolean | `false` | Cut text that is longer than its field instead of failing. Numbers are never cut. |

### 5.13.2 Schemas <a id="formats.flatfile.schema"></a>

A YAML schema is a map with these keys:

- `form`: `FIXEDWIDTH`, `FLATFILE` or `COPYBOOK` (default `FLATFILE`). `COPYBOOK` only changes the default of `missingValues`.
- `values`: the elements of a single record layout, or `segments`: several layouts, each with an `id`, a `tag` and `values`.
- `tag: {length: N}`: with several segments, every record starts with an N-character tag that names its segment (`tag` of the segment, padded with spaces). The tag is not one of the record's values; the writer writes it.
- `structures`: groups of segments read into one object, each with an `id` and `data`, a list of items: `{idRef: SEGMENT}` or `{groupId: NAME, items: [...]}`, each with `usage` (`M`, the default, mandatory; `O` or `C` optional) and `count` (default 1, a number, or `'>1'` for any number). An item with a count other than 1 reads as an array.

An element is a map:

| Key | Meaning |
| --- | --- |
| `name` | The key of the value in the record. `filler: true` (or the name `FILLER`) makes the element space that is never read or written. |
| `type` | `String` (default), `Integer`, `Decimal`, `Boolean`, `Date`, `DateTime`, `LocalDateTime`, `Time`, `LocalTime`, `Zoned`, `Packed`, `Binary` or `Bytes`. |
| `length` | Characters, or bytes when records are measured in bytes ([5.13.4](#formats.flatfile.reader)). `Packed` is bytes (two digits each, the last half-byte the sign); `Binary` is 1, 2, 4, 8 or 16 bytes. |
| `count` | Repetitions; a count other than 1, or a `dependsOn`, makes the element read as an array. |
| `dependsOn` | The name of an earlier numeric value of the segment that holds the actual number of occurrences (at most `count`). |
| `values` | Makes the element a group: an object (an array of objects with `count`) of the nested elements. |
| `usage` | `M` marks the value required (see `checkRequired`). |
| `default` | The value read for a missing field and written for an absent one. |
| `format` | `justification` (`LEFT`, the default for text; `RIGHT`, the default for numbers; `NONE`), `fill` (`SPACE`, `ZEROES`, the default for `Integer`, `Decimal` and `Zoned`, `NONE` or one character), `sign` (`NEGATIVE_ONLY`, the default: `-` before negative digits; `ALWAYS`: `+` or `-`; `UNSIGNED`; `LEADING` and `TRAILING`: the sign in the first or last position; `OVERPUNCH`, the default for `Zoned`: the sign combined with the last digit), `implicit` (implied decimal places), `pattern` (for dates and times, as in `as Date {format: …}`; without it ISO text), `trueValue` and `falseValue` (for `Boolean`, default `Y` and `N`), and `signed` (for `Binary` and `Packed`, default true). |

A schema declares at most 100 000 elements, nests groups at most 32 deep, and describes records of at most 16 MiB.

```yaml
form: FIXEDWIDTH
values:
  - { name: id, type: Integer, length: 5 }
  - { name: customer, length: 10 }
  - { name: total, type: Decimal, length: 8, format: { implicit: 2 } }
```

With this schema, `00042Ann       00001250` reads as `{id: 42, customer: "Ann", total: 12.5}`.

### 5.13.3 COBOL copybooks <a id="formats.flatfile.copybook"></a>

A copybook is UTF-8 text, read as a schema of form `COPYBOOK`. Columns 1 to 6 and 73 on are ignored when column 7 is an indicator (lines whose first six columns are digits or spaces); `*` and `/` in column 7, and `*>` comments, are skipped. Every level-01 record becomes a segment named by it; data items outside a record form a segment named `record`. Several records need `segmentIdent`.

- `PIC X(n)`, `PIC A(n)`: text of n characters. Edited pictures (`Z`, `*`, `$`, `,`, `.`, `+`, `-`, `B`, `0`, `/`, `CR`, `DB`) are text too.
- `PIC 9(n)V9(m)`: an unsigned number of n + m digits with m implied decimal places. A number has at most 38 digits, as in the COBOL compilers that allow the most; a longer picture is an error ("the picture `9(39)` has more than 38 digits, the most a number has"). With `S` it is `Zoned` (the sign overpunched in the last digit), or, with `SIGN LEADING SEPARATE` or `SIGN TRAILING SEPARATE`, a number with its own sign character. `SIGN LEADING` without `SEPARATE` is an error.
- `USAGE COMP`, `COMP-4`, `COMP-5`, `BINARY`: `Binary` of 2 bytes for up to 4 digits, 4 for up to 9, 8 for up to 18 and 16 for up to 38. `COMP-3`, `PACKED-DECIMAL`: `Packed` of digits / 2 + 1 bytes. `COMP-1` and `COMP-2` read as 4 and 8 raw bytes (`Bytes`). A group's usage applies to its items.
- `OCCURS n TIMES` repeats an item; `OCCURS m TO n TIMES DEPENDING ON x` is `count: n, dependsOn: x`.
- `REDEFINES` items are skipped (they take no space of their own), as are levels 66 and 88; `FILLER` and unnamed items take space only. `VALUE`, `JUSTIFIED`, `SYNC`, `BLANK WHEN ZERO` and `INDEXED BY` are ignored.
- A record, with its repeated items, is at most 16 MiB long; a longer one is an error.

### 5.13.4 Reader <a id="formats.flatfile.reader"></a>

Records are measured in bytes when the encoding is a single-byte charset (ISO-8859-1, US-ASCII, windows-125x, the EBCDIC code pages) or the schema has `Packed`, `Binary` or `Bytes` fields (then the encoding must be single-byte or UTF-8); otherwise the input is decoded first (a UTF-8 BOM is dropped) and lengths count characters.

`recordParsing` decides where records end:

- `strict`: every record is a line, ended by `\n`, `\r\n` or `\r` (EBCDIC also ends lines with NEL), and MUST be exactly as long as its segment. An empty line is an error; a final terminator is optional.
- `lenient`: lines may be shorter (the missing fields are missing) or longer (the rest is ignored); empty lines are skipped.
- `noTerminator`: records follow each other without terminators, each as long as its segment.
- `singleRecord`: the whole input is one record, read leniently.

With binary fields, `strict` and `lenient` records are measured by their segments and then followed by a terminator (required between records in `strict`).

A field is missing when it is empty or, by `missingValues`, all spaces, all `0` or all NUL; with `none` every field is read. A `Binary` or `Bytes` field is never missing, since every byte pattern is a value (all NUL is the number 0), except when a lenient record ends before it. A missing value is left out of the record object (or is `""` with `keepEmptyStrings`, or the element's `default`). Text is trimmed of its fill on the side opposite its justification. Numbers are read with their sign rule, fill and implied decimals (`00001250` with `implicit: 2` is `12.5`); a `Decimal` without `implicit` may contain a `.`. Signs MUST use the standard codes: an overpunched digit is `0` to `9`, `{`, `A` to `I` (positive), `}` or `J` to `R` (negative); the last half-byte of a packed number, and the zone of the last byte of an EBCDIC zoned number, is `C`, `A`, `E` or `F` (positive) or `D` or `B` (negative), and the other zoned bytes have zone `F`. A negative sign in an unsigned field (`signed: false`, or a copybook picture without `S`) is an error, as the writer refuses a negative number there. A record that ends inside a binary field is an error, in `lenient` parsing too. A field that does not parse is an error naming the field, the record number (as the line) and its position (as the column). Repeated values read as arrays without their trailing missing occurrences.

The result is an array of record objects for a single layout, an array of one-entry objects keyed by segment id for several segments (`[{HDR: {…}}, {ITM: {…}}]`), or, with a structure, an object of the structure's items. A record with an unknown tag, a segment the structure does not expect there, and a missing mandatory item are errors.

### 5.13.5 Writer <a id="formats.flatfile.writer"></a>

The writer takes the shapes the reader produces: an array of records (or a single record object) for one layout, an array of one-entry objects for several segments, or an object for a structure. Every record is written field by field in schema order and followed by `recordTerminator`:

- Every value MUST have its field's type: a String field takes any scalar's text, number fields (`Integer`, `Decimal`, `Zoned`, `Packed`, `Binary`) take Numbers, `Boolean` takes Booleans, `Bytes` takes Binaries, and each date or time type takes exactly that Lina type. Anything else is an error ("cannot write a String as a number"); nothing is converted.
- A record takes only the fields of its layout, each once, and a structure only its items: another key, or a key twice, is an error ("the record has the key `Customer`, which is not a field of the schema"), since its value would be lost.
- Text is padded with its fill according to its justification. Text longer than its field is an error, unless `trimValues` cuts it. Text with a line break (`\n`, `\r`, and NEL in EBCDIC) is an error when records end with a line break (`recordTerminator` `lf`, `cr` or `crlf`), since it would split the record.
- Numbers are never rounded: a number with more decimal places than its implied decimals is an error ("the value `12.345` has more decimal places than the field's 2"). Numbers are written with their sign rule (`-0012` for `-12` in five zero-filled positions, `  -12` with space fill). A number that does not fit, and a negative number in an unsigned field, are errors.
- `Zoned` writes overpunched digits (in EBCDIC the sign is the zone of the last byte, `C` or `D`); `Packed` and `Binary` write their bytes; dates and times use `pattern`.
- A field without a value (absent or null) is written as its `default`, or as missing: all spaces, `0` or NUL by `missingValues` (with `none`, all fill). A `Binary` or `Bytes` field has no missing pattern and is written as NUL bytes, which read as 0.
- A repeated element writes `count` occurrences, the absent ones as missing; with `truncateDependingOn` and `dependsOn` it writes as many as its count field says, and a count field without a value is written as the array's size.

The output is in the `encoding`; a character it cannot represent is an error.

### 5.13.6 Streaming <a id="formats.flatfile.streaming"></a>

Without a structure, [`read_records`](#formats.common.streaming) yields the records one at a time, holding one record (and, for byte records, one read buffer) in memory; `payload map …` over a flat file streams. A structure is read whole.

## 5.14 Excel <a id="formats.excel"></a>

MIME type `application/xlsx`, alias `application/vnd.openxmlformats-officedocument.spreadsheetml.sheet`, id `excel`, extension `xlsx`; cargo feature `xlsx`. Workbooks are Office Open XML spreadsheets (`.xlsx`); the older binary `.xls` format is not supported.

### 5.14.1 Properties <a id="formats.excel.properties"></a>

| Side | Property | Type | Default | Meaning |
| --- | --- | --- | --- | --- |
| both | `header` | Boolean | `true` | The first row of a table names its columns. |
| both | `tableOffset` | String | | The top-left cell of the tables, such as `B3`. |
| reader | `ignoreEmptyLine` | Boolean | `true` | Skip rows without a value. |
| reader | `zipBombCheck` | Boolean | `true` | Refuse archives whose entries inflate suspiciously ([5.14.2](#formats.excel.reader)). |

### 5.14.2 Reader <a id="formats.excel.reader"></a>

A workbook reads as an object with one entry per sheet, in workbook order, keyed by sheet name; each sheet is an array of row objects.

- The table starts at `tableOffset`; rows above it and columns to its left are ignored. Without it the table starts at the sheet's first row and first column that hold a value.
- The table's columns run from its first column to the last column that holds a value in any of its rows, the header row included. With `header=true` the table's first row names the columns; an empty header cell (every cell, when that row is empty), and a column to the right of the header, is named by its column letter. With `header=false` every column is named by its letter (`A`, `B`, …).
- Every row has an entry for every column of the table, so all rows have the same keys; empty cells are null. With `ignoreEmptyLine=false`, rows without values between the table's rows read as rows of nulls.
- Text is a String, with its `_xHHHH_` escapes decoded (`_x000D_` is a carriage return, `_x005F_` an underscore); numbers are Numbers (integral values without a fraction), booleans are Booleans, error cells are their text (`#DIV/0!`), formula cells are their cached value. A number is a date by its number format: a date format (`yyyy-mm-dd`) gives a Date (a LocalDateTime when the number has a time of day), a date-and-time format a LocalDateTime, a time format a LocalTime (a LocalDateTime from serial 1 on), and an elapsed-time format (`[h]:mm`) a Period. Both the 1900 and the 1904 date systems are read.

Before anything is parsed, every entry of the archive is inflated once and counted: an archive MUST have at most 10 000 entries that inflate to at most 512 MiB in total, no entry may inflate to more than it declares, and with `zipBombCheck=true` no entry above 1 MiB may inflate more than 100 times ("the entry `NAME` inflates N times, which looks like a zip bomb; …"). A workbook reads at most 10 million cells. Only the parts a workbook needs are parsed (`[Content_Types]`, relationships, workbook, shared strings, styles, sheets), by a tokenizer that expands no entities other than the predefined and numeric ones.

### 5.14.3 Writer <a id="formats.excel.writer"></a>

The value is an object of sheets (name to an array of row objects, or a single row object, or null for an empty sheet) or an array of rows, written as the sheet `Sheet1`. A sheet's columns are the keys of its rows, in the order they first appear; every value goes in the column of its key, and with `header=true` the first row names the columns. A row MUST NOT have a key twice ("the row has the key `a` twice; a row has one cell per column"). Strings become shared strings (a Binary too, when its bytes are UTF-8 text), numbers numbers, booleans booleans; a Date becomes a date cell formatted `yyyy-mm-dd`, a LocalDateTime one formatted `yyyy-mm-dd hh:mm:ss`, a LocalTime one formatted `hh:mm:ss` (dates before 1900-03-01 are written as text); null leaves the cell empty; arrays and objects are an error. A cell holds a double and no time zone, so a number that a double does not hold exactly (more than about 15 significant digits, such as `9007199254740993`), a LocalDateTime or LocalTime finer than a millisecond (`10:30:15.1234`), which the reader reads to the millisecond, and a DateTime or Time with a zone are errors instead of being changed; write such a number as a String, and round such a time. Text characters XML cannot hold (controls other than tab and line feed, U+FFFE, U+FFFF) and carriage returns, which XML parsers turn into line feeds, are written as `_xHHHH_` escapes, and an underscore that would start such an escape as `_x005F_`, so text reads back unchanged. Sheet names MUST have 1 to 31 characters, no control characters, none of `[]:*?/\`, MUST NOT start or end with `'`, and MUST be unique ignoring case. The archive's entries are deflated with fixed timestamps, so the same value always gives the same bytes.

## 5.15 Avro <a id="formats.avro"></a>

MIME type `application/avro`, aliases `avro/binary`, `application/x-avro-binary`, id `avro`, extension `avro`; cargo feature `avro`.

### 5.15.1 Properties <a id="formats.avro.properties"></a>

| Side | Property | Type | Default | Meaning |
| --- | --- | --- | --- | --- |
| both | `schemaUrl` | String | | The Avro schema (JSON) ([5.1.10](#formats.common.resources)). Required for writing and for reading a single value. |
| reader | `streaming` | Boolean | `false` | On the command line, requests streaming ([5.1.9](#formats.common.streaming)). |

### 5.15.2 Reader <a id="formats.avro.reader"></a>

Input that starts with the bytes `Obj` 0x01 is an object container file: it reads as an array of its values, decoded with the schema the file carries (a `schemaUrl` is not used for reader schema resolution). The `null`, `deflate` and `snappy` codecs are supported; others are an error. Any other input is one value in Avro's binary encoding, decoded with the schema `schemaUrl` names; bytes after the value are an error. An empty input without `schemaUrl` is an error that says so ("the Avro input is empty: …"); with one, it is a value of zero bytes, such as `null`.

| Avro | Value |
| --- | --- |
| `null`, `boolean` | Null, Boolean |
| `int`, `long`, `float`, `double` | Number, a `float` as its shortest text (`0.1`, not the `0.10000000149011612` of the double it widens to); NaN and infinities read as null |
| `string`, `enum` | String (an enum its symbol) |
| `bytes`, `fixed` | Binary |
| `record`, `map` | Object (record fields in schema order) |
| `array` | Array |
| union | the value of its branch |
| `decimal` (`bytes` or `fixed`) | Number with the schema's scale |
| `uuid` | String |
| `date` | Date |
| `time-millis`, `time-micros` | LocalTime |
| `timestamp-millis`, `timestamp-micros` | DateTime in UTC |
| `local-timestamp-millis`, `local-timestamp-micros` | LocalDateTime |

Other logical types read as their base type. Schemas and values nest at most 200 levels (records, arrays, maps and unions each count). A read decodes at most 64 values per input byte (and inflated block byte) plus one million, so that blocks of zero-size values cannot expand without bound, and blocks inflate to at most 512 MiB in total.

### 5.15.3 Writer <a id="formats.avro.writer"></a>

An Avro record or map with a repeated key fails with `LR007`. The writer writes an object container file with the `null` codec, the schema (as compact JSON) and a sync marker derived from the schema, so the same value and schema always give the same bytes. An array is written as one value per item, unless the schema itself is an array; any other value is written as one value. Values convert as the reader maps them, in reverse, and MUST have the Lina type the reader gives: `string` takes Strings (and URIs), `bytes` Binaries, `int` and `long` whole Numbers in range, `float` and `double` Numbers, and each logical type only its own type (a `timestamp-*` a DateTime, a `local-timestamp-*` a LocalDateTime, a `time-*` a LocalTime, a `date` a Date). Nothing is converted implicitly and no value is changed: a `decimal` with more decimal places than its scale or more digits than its precision, a time or timestamp finer than its type's unit (`10:00:00.0001` for a `time-millis`), and a `float` or `double` beyond its range, are errors instead of being rounded or becoming infinity. A number is rounded to a `float` or `double` once, from its exact value, and is beyond the range only when it rounds to an infinity, so `3.4028235E+38`, the shortest text of the largest `float`, is written as that `float`. A record takes only its own fields: a key that is not one of them is an error. A union takes the first branch the value fits, the first with which the whole value could be written: a record branch fits an object whose keys are all its fields, whose values fit them and that has every field without a default or null, an array or map branch fits when every item fits, and a `float` branch a number within its range; a record field without a value takes its `default`, or null when its type allows null, and is otherwise an error. A name that refers to a `decimal` fixed type stands for the decimal, on the reader too. A value that does not fit its schema is an error naming its path (`[0].status`).

### 5.15.4 Streaming <a id="formats.avro.streaming"></a>

[`read_records`](#formats.common.streaming) yields the values of a container file block by block, holding one block in memory.

## 5.16 Protobuf <a id="formats.protobuf"></a>

MIME type `application/protobuf`, aliases `application/x-protobuf`, `application/vnd.google.protobuf`, id `protobuf`, extension `protobuf`; cargo feature `protobuf`. The input or output is one message in the Protobuf binary wire format.

### 5.16.1 Properties <a id="formats.protobuf.properties"></a>

| Side | Property | Type | Default | Meaning |
| --- | --- | --- | --- | --- |
| both | `descriptorUrl` | String | | A compiled descriptor set (`FileDescriptorSet`), as `protoc --include_imports --descriptor_set_out=FILE` writes it ([5.1.10](#formats.common.resources)). Required. |
| both | `messageType` | String | | The full name of the message, such as `shop.Order` (a leading `.` is allowed). Required. |

### 5.16.2 Reader <a id="formats.protobuf.reader"></a>

A tag must use a [valid field number](https://protobuf.dev/programming-guides/proto3/#assigning) from 1 through 536,870,911. A descriptor must give each field in a message a unique name and number and leave numbers 19,000 through 19,999 unused.

A message reads as an object of its fields in declaration order. Fields not on the wire are left out, which includes proto3 fields at their default value. Repeated fields are arrays (packed or not), map fields objects, enums the names of their values (an unknown number stays a number), 64-bit integers exact numbers, `float` and `double` Numbers (a `float` as its shortest text, `0.1`; NaN and infinities as null, as in Avro), `bytes` Binaries, nested messages and groups objects. A map entry without its key or value on the wire takes that field's default: `0`, `false`, `""`, an empty Binary, the enum's first value, or the message read from no fields (an integer key `0`, a `bool` key `false`). If a singular scalar occurs more than once, the last value wins. Multiple occurrences of a singular embedded message or group [merge recursively](https://protobuf.dev/programming-guides/encoding/#last-one-wins), appending repeated items in wire order. Switching members of a `oneof` clears the previous member. For duplicate map keys, including keys in `Struct`, the last value occupies the first key's position. Fields the descriptor does not know are skipped. A known field with an incompatible wire type is an error. A packable repeated field accepts both packed and unpacked values. Well-known types read as the values they stand for: `google.protobuf.Timestamp` as a DateTime in UTC, `Duration` as a Period, the wrappers (`Int32Value`, `StringValue`, …) as their value, `Struct`, `ListValue` and `Value` as objects, arrays and values, `Empty` as `{}`. Messages nest at most 100 levels, as in the reference runtimes.

### 5.16.3 Writer <a id="formats.protobuf.writer"></a>

An object is written as the message, fields in field-number order. A key that is not a field of the message, a key given twice, and two members of one `oneof` with values are errors, since the reader would keep only one of them. Null values are not written, nor are proto3 fields without presence (not `optional`, not in a `oneof`) at their default (for an enum, its value 0, by name or number). Repeated scalars are packed in proto3 and editions files and when the field says `packed = true`. Values convert as the reader maps them, in reverse, and MUST have the field's type: numeric fields take Numbers (whole and in range for the integer types; a `float` or `double` beyond its range, one that rounds to an infinity, is an error; a number is rounded to a `float` once, from its exact value), `bool` Booleans, `string` Strings, `bytes` Binaries, and an enum its value's name or number. A map field takes an Object with unique keys. For a map with integer or `bool` keys the writer takes the text the reader gives (`"-3"`, `"true"`). Nothing is converted implicitly: `"5"` for an `int64` and `5` for a `string` are errors ("cannot write a String as the Protobuf `int64` field `id`"). The well-known types are written from the values the reader gives for them; a `google.protobuf.Value` takes null, Booleans, Numbers, Strings, objects and arrays.
