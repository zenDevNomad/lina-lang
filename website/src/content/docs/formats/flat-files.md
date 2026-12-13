---
title: Flat files and copybooks
description: Read and write fixed-width records and COBOL copybook layouts with Lina.
sidebar:
  order: 14
---

Flat files hold records with a fixed layout: every field has a position and a width. Lina reads and writes fixed-width text and COBOL records, including zoned, packed and binary numbers, from a schema that describes the layout.

| | |
| --- | --- |
| Media type | `application/flatfile` |
| Short name | `flatfile` |
| File extension | none: declare the format with an `input` directive |

## Schemas

The `schemaPath` property is required and names the layout. In `input` and `output` directives it is looked up next to the script and in the `--path` directories. Two kinds of schema are understood:

- a YAML schema, described below;
- a COBOL copybook, when the file name ends in `.cpy`, `.cbl`, `.cob` or `.copybook`.

A YAML schema is a map. Its `form` says what kind of file it describes: `FIXEDWIDTH` or `FLATFILE` for text records (the two behave the same), or `COPYBOOK` for mainframe records, which only changes the default of `missingValues`. A schema for one record layout lists its fields under `values`, in the order they appear in a record:

```yaml title="orders.ffd" test="read" file="orders.ffd"
form: FIXEDWIDTH
values:
  - { name: id, type: Integer, length: 5 }
  - { name: customer, length: 10 }
  - { name: total, type: Decimal, length: 8, format: { implicit: 2 } }
  - { name: shipped, type: Date, length: 8, format: { pattern: "yyyyMMdd" } }
```

Each field has a `name`, a `length` and a `type`: `String` (the default), `Integer`, `Decimal`, `Boolean`, `Date`, `DateTime`, `LocalDateTime`, `Time`, `LocalTime`, `Zoned`, `Packed`, `Binary` or `Bytes`. Other keys of a field:

| Key | Meaning |
| --- | --- |
| `count`, `dependsOn` | Repeat the field; it then reads as an array. `dependsOn` names an earlier field that holds the actual number of repetitions. |
| `values` | Nested fields, making the field a group (an object). |
| `default` | The value read for a missing field and written for an absent one. |
| `usage` | `M` marks the field as required (see `checkRequired`). |
| `filler` | `true` for space that is never read or written. |
| `format` | `justification` (`LEFT`, `RIGHT`, `NONE`), `fill` (`SPACE`, `ZEROES`, `NONE` or one character), `sign` (`NEGATIVE_ONLY`, `ALWAYS`, `UNSIGNED`, `LEADING`, `TRAILING`, `OVERPUNCH`), `implicit` (implied decimal places), `pattern` (for dates and times), `trueValue` and `falseValue` (for booleans), `signed` (for binary and packed numbers). |

Text is left-justified and padded with spaces; numbers are right-justified and padded with zeros, unless `format` says otherwise.

A file can mix several kinds of record, such as a header line, item lines and a trailer. Each kind is a *segment*: an entry of `segments` with an `id`, the `tag` text its records start with, and its own `values`. The schema's `tag: { length: N }` says how many leading characters hold that tag; the tag is not part of the record's values, and the writer adds it.

A *structure* says how segments combine into one document: an entry of `structures` with an `id` and `data`, a list of items in file order. An item is `{ idRef: HDR }` for a segment, or `{ groupId: lines, items: [...] }` for a group of items read as one object. Each item may have a `count` (a number, or `'>1'` for any number of repetitions) and a `usage`: `M` (the default) when it must be present, `O` or `C` when it may be absent.

## Reading flat files

For a single layout, the result is an array with one object per record. A field that is missing (blank, or as `missingValues` says) is left out of the object.

```text title="orders.txt" test="read" input
00042Ann       0000125020240305
00043Bartholome0000009920240306
```

```lina title="orders.lina" test="read"
input payload: Any format application/flatfile schemaPath="orders.ffd"
output application/json
---
payload
```

```json title="Output" test="read" output
[
  {
    "id": 42,
    "customer": "Ann",
    "total": 12.5,
    "shipped": "2024-03-05"
  },
  {
    "id": 43,
    "customer": "Bartholome",
    "total": 0.99,
    "shipped": "2024-03-06"
  }
]
```

`implicit: 2` places the decimal point two digits from the right, so `00001250` is `12.5`. With several segments the result is an array of one-entry objects keyed by segment id; with a structure it is one object. A record without a structure is read one at a time, so a `map` over a large flat file streams.

`recordParsing` decides where records end:

- `strict` (the default): every record is one line of exactly the segment's length.
- `lenient`: lines may be shorter (missing fields) or longer (the rest is ignored); empty lines are skipped.
- `noTerminator`: records follow each other without line breaks.
- `singleRecord`: the whole input is one record.

A record that ends inside a binary field is an error, with `lenient` parsing too. Signed numbers must use the standard sign codes: an overpunched last digit is `{`, `A` to `I` (positive) or `}`, `J` to `R` (negative), and a packed or EBCDIC zoned number ends in a `C`, `A`, `E` or `F` (positive) or `D` or `B` (negative) half-byte. Any other sign code is an error, not a guess.

### Reader properties

| Property | Values | Default | Meaning |
| --- | --- | --- | --- |
| `schemaPath` | path | | The YAML schema or copybook. Required. |
| `structureIdent` | String | the only structure | The structure to read records into. |
| `segmentIdent` | String | | The one segment every record has, when the schema has several. |
| `encoding` | charset name | `UTF-8` | The charset of text fields. EBCDIC code pages `IBM037`, `IBM01140` and `IBM500` are supported. |
| `recordParsing` | `strict`, `lenient`, `noTerminator`, `singleRecord` | `strict` | How records are delimited (see above). |
| `missingValues` | `none`, `spaces`, `zeroes`, `nulls` | `nulls` for copybooks, `spaces` otherwise | Which field contents count as "no value". |
| `keepEmptyStrings` | Boolean | `false` | Read a missing text field as `""` instead of leaving it out. |
| `truncateDependingOn` | Boolean | `false` | A field with `dependsOn` takes only the space of its actual repetitions, not its maximum. |
| `checkRequired` | Boolean | `false` | A missing value of a field with `usage: M` is an error. |
| `streaming` | Boolean | `false` | Read the payload record by record when the script can stream (a schema without a structure). See [Streaming](/lina/guide/streaming/). |

## Writing flat files

The writer takes the same shapes the reader produces. Each record is written field by field in schema order, padded to the field widths, and followed by `recordTerminator`. Text that is too long is an error unless `trimValues=true`; a number that does not fit is always an error. Values must have their field's type: number fields take Numbers, `Boolean` fields Booleans, date fields the matching date or time value; only `String` fields take the text of any simple value. Numbers are never rounded, so `12.345` in a field with two implied decimals is an error; round it in the script first.

```lina title="customers.lina" test="copybook"
output application/flatfile schemaPath="customer.cpy"
---
[
  { "CUST-ID": 7, "CUST-NAME": "ADA", BALANCE: 1250.5 },
  { "CUST-ID": 12, "CUST-NAME": "GRACE", BALANCE: -3.75 }
]
```

```text title="Output" test="copybook" output
0007ADA     +0125050
0012GRACE   -0000375
```

### Writer properties

| Property | Values | Default | Meaning |
| --- | --- | --- | --- |
| `schemaPath` | path | | The YAML schema or copybook. Required. |
| `structureIdent` | String | the only structure | The structure the value is written from. |
| `segmentIdent` | String | | The segment to write, when the schema has several. |
| `encoding` | charset name | `UTF-8` | The charset of text fields; a character it lacks is an error. |
| `recordTerminator` | `lf`, `cr`, `crlf`, `none` | `lf` | Written after every record, the last one included. |
| `missingValues` | `none`, `spaces`, `zeroes`, `nulls` | `nulls` for copybooks, `spaces` otherwise | How a field without a value is filled. |
| `trimValues` | Boolean | `false` | Cut text that is longer than its field instead of failing. |
| `truncateDependingOn` | Boolean | `false` | Write only as many repetitions of a `dependsOn` field as its count field says. |
| `checkRequired` | Boolean | `false` | A missing value of a field with `usage: M` is an error. |

## COBOL copybooks

A copybook describes the same layout in COBOL. Columns 1 to 6 and from 73 on are ignored when the lines use the classic fixed columns; comment lines (`*` or `/` in column 7, or `*>`) are skipped. Each level-01 record becomes a segment. The customer layout written above is:

```text title="customer.cpy" test="copybook" file="customer.cpy"
       01  CUSTOMER-REC.
           05  CUST-ID        PIC 9(4).
           05  CUST-NAME      PIC X(8).
           05  BALANCE        PIC S9(5)V99 SIGN LEADING SEPARATE.
```

How pictures map onto fields:

| Copybook | Field |
| --- | --- |
| `PIC X(n)`, `PIC A(n)`, edited pictures | text of n characters |
| `PIC 9(n)V9(m)` | an unsigned number with m implied decimal places |
| `PIC S9(n)` | a zoned number, the sign combined with the last digit; with `SIGN LEADING SEPARATE` or `SIGN TRAILING SEPARATE` a separate sign character |
| `COMP`, `COMP-4`, `COMP-5`, `BINARY` | a binary number of 2, 4 or 8 bytes |
| `COMP-3`, `PACKED-DECIMAL` | a packed decimal |
| `COMP-1`, `COMP-2` | 4 or 8 raw bytes |
| `OCCURS n TIMES`, `OCCURS m TO n TIMES DEPENDING ON x` | a repeated field |
| `REDEFINES`, levels 66 and 88 | skipped |

Reading the records back with the same copybook gives the values again:

```text title="customers.txt" test="copyread" input
0007ADA     +0125050
0012GRACE   -0000375
```

```text title="customer.cpy" test="copyread" file="customer.cpy"
       01  CUSTOMER-REC.
           05  CUST-ID        PIC 9(4).
           05  CUST-NAME      PIC X(8).
           05  BALANCE        PIC S9(5)V99 SIGN LEADING SEPARATE.
```

```lina title="read-customers.lina" test="copyread"
input payload: Any format application/flatfile schemaPath="customer.cpy"
output application/json
---
payload map (customer) -> {
  id: customer."CUST-ID",
  name: customer."CUST-NAME",
  balance: customer.BALANCE
}
```

```json title="Output" test="copyread" output
[
  {
    "id": 7,
    "name": "ADA",
    "balance": 1250.5
  },
  {
    "id": 12,
    "name": "GRACE",
    "balance": -3.75
  }
]
```

Records with packed or binary fields are measured in bytes; read them from a binary file with a single-byte `encoding` such as `ISO-8859-1` or `IBM037`.

## Next steps

- [Streaming](/lina/guide/streaming/): process large record files in constant memory.
- [CSV](/lina/formats/csv/): delimited records.
- [Data formats overview](/lina/formats/)
