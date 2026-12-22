---
title: XML
description: How Lina reads XML into objects, writes objects as XML, and the properties of the XML reader and writer.
sidebar:
  order: 2
---

| | |
| --- | --- |
| Media type | `application/xml` (also `text/xml`, any `*/xml`, and any `+xml` suffix such as `application/soap+xml`) |
| Short name | `xml` |
| File extension | `.xml` |

## Reading XML

An XML document becomes an object with one key, the root element. Each element becomes a key; its value is:

- an object of its child elements, in document order, when it has children. Repeated element names stay repeated, so use the multi-value selector `.*name` to get all of them;
- otherwise its text, as a String (`<price>18.50</price>` is the string `"18.50"`; convert it with `as Number`, or declare the input's type, see [Typed elements and attributes](#typed-elements-and-attributes));
- null when the element is empty or holds only whitespace (`<note/>`).

Attributes belong to the element's key and are selected with `.@name`. Namespaced names are written `prefix#name` once the prefix is declared with `ns` in the header. Mixed content (text between child elements) is kept as `__text` entries, and text from a CDATA section carries the metadata `cdata: true`.

```xml title="catalog.xml" test="read" input
<?xml version="1.0" encoding="UTF-8"?>
<catalog updated="2024-05-02">
  <book id="b1" lang="en">
    <title>Small Rivers</title>
    <price currency="EUR">18.50</price>
  </book>
  <book id="b2">
    <title>Night Trains</title>
    <price currency="EUR">22</price>
    <note/>
  </book>
</catalog>
```

```lina title="books.lina" test="read"
output application/json
---
{
  updated: payload.catalog.@updated,
  books: payload.catalog.*book map (book) -> {
    id: book.@id,
    lang: book.@lang ?? "unknown",
    title: book.title,
    price: book.price as Number,
    currency: book.price.@currency,
    note: book.note
  }
}
```

```json title="Output" test="read" output
{
  "updated": "2024-05-02",
  "books": [
    {
      "id": "b1",
      "lang": "en",
      "title": "Small Rivers",
      "price": 18.5,
      "currency": "EUR",
      "note": null
    },
    {
      "id": "b2",
      "lang": "unknown",
      "title": "Night Trains",
      "price": 22,
      "currency": "EUR",
      "note": null
    }
  ]
}
```

The reader never fetches anything from the network or the file system. A `DOCTYPE` is checked and kept as the `docType` metadata of the document; entities declared in it are applied only with `supportDtd=true`.

### Read invoice items

Read the invoice number from an attribute and collect all the `item` elements, including their prices.

```xml title="invoice.xml" test="xml" input
<invoice number="2041">
  <item price="3.5">Notebook</item>
  <item price="1.2">Pencil</item>
</invoice>
```

```lina title="invoice.lina" test="xml"
output application/json
---
{
  number: payload.invoice.@number as Number,
  items: payload.invoice.*item map (item) -> {
    name: item,
    price: item.@price as Number
  }
}
```

```json title="Output" test="xml" output
{
  "number": 2041,
  "items": [
    {
      "name": "Notebook",
      "price": 3.5
    },
    {
      "name": "Pencil",
      "price": 1.2
    }
  ]
}
```

Use `as Number` to convert the text in each attribute.

### Typed elements and attributes

When the `input` directive declares the document's type, element text and attribute values are read as the declared types as the document is read. Declare attributes with `name @(attr: Type)` or as `"@attr"` fields, the text of an element that also has attributes as `"#text"`, and a repeated element with `name*`. Text declared `String` stays text, and an empty element becomes `null` where the type allows it:

```xml title="order.xml" test="typed" input
<order id="41" rush="true">
  <placed>2024-05-01T10:30:00Z</placed>
  <customer vip="false">Ada</customer>
  <line sku="0012"><qty>2</qty><price>9.50</price></line>
  <line sku="0013"><qty>1</qty><price>0.25</price></line>
  <weight/>
</order>
```

```lina title="order.lina" test="typed"
type Line = { "@sku": String, qty: Number, price: Number }
input payload: {
  order @(id: Number, rush: Boolean): {
    placed: DateTime,
    customer: { "@vip": Boolean, "#text": String },
    line*: Line,
    weight: Number | Null
  }
} format application/xml
output application/json
---
do {
  var order = payload.order
  ---
  {
    next: order.@id + 1,
    rush: order.@rush,
    month: order.placed.month,
    vip: order.customer.@vip,
    total: sum(order.*line map (line) -> line.qty * line.price),
    skus: order.*line map (line) -> line.@sku,
    weight: order.weight
  }
}
```

```json title="Output" test="typed" output
{
  "next": 42,
  "rush": true,
  "month": 5,
  "vip": false,
  "total": 19.25,
  "skus": [
    "0012",
    "0013"
  ],
  "weight": null
}
```

Text that does not read as its declared type stops the run before the script runs, with `LI006` and the element path, such as `.order.line[1].qty`. An XML Schema bound with `schema` works the same way; see [Types and schemas](/lina/guide/types-and-schemas/#xsd).

### Reader properties

| Property | Values | Default | Meaning |
| --- | --- | --- | --- |
| `nullValueOn` | `"blank"`, `"empty"`, `"none"` | `"blank"` | `"blank"`: empty and whitespace-only text is null. `"empty"`: only empty text is null and whitespace is kept. `"none"`: no text becomes null. |
| `supportDtd` | Boolean | `false` | Apply the internal DTD subset: entity declarations and attribute defaults. External DTDs are always refused. |
| `maxEntityCount` | Number | `1000000` | The most entity expansions allowed in one document, nested ones included, a guard against entity bombs. |
| `maxEntitySize` | Number | `67108864` | The most bytes of text the entity expansions of one document may add in all (64 MiB), a guard against a few references to one huge entity; a negative value removes the limit. |
| `maxAttributeSize` | Number | `524288` | The longest attribute value, in UTF-16 code units; a negative value removes the limit. |
| `streaming` | Boolean | `false` | Read the payload record by record when the script can stream. |

## Writing XML

The value to write must be an object with exactly one key, which becomes the root element. Each entry becomes an element:

| Value | Written as |
| --- | --- |
| object | child elements (`{}` is an empty element) |
| array | one element per item, all with the key's name |
| null, `""` | an empty element (or `xsi:nil="true"` with `writeNilOnNull=true`) |
| string with metadata `cdata: true` | a CDATA section |
| binary | base64 text marked as `xsd:base64Binary` |
| other values | their text |

Give a key attributes with `@(name: value)` after it, and a namespace with `prefix#name`. Namespace declarations are added on the first element that needs them. A Binary attribute value is written as base64 text.

```lina title="invoice.lina" test="write"
output application/xml writeDeclaration=false, skipNullOn="elements"
ns inv http://example.com/invoice
---
{
  inv#invoice @(number: "2024-118", status: null): {
    inv#customer: "Ada Lovelace",
    inv#line @(sku: "A-001"): 2,
    inv#line @(sku: "B-114"): 1,
    inv#memo: null
  }
}
```

```xml title="Output" test="write" output
<inv:invoice xmlns:inv="http://example.com/invoice" number="2024-118" status="null">
  <inv:customer>Ada Lovelace</inv:customer>
  <inv:line sku="A-001">2</inv:line>
  <inv:line sku="B-114">1</inv:line>
</inv:invoice>
```

`skipNullOn="elements"` dropped the empty `memo` element but kept the null attribute, which is written as the text `null`; use `skipNullOn="everywhere"` to drop both.

The attributes are written like object fields: `(more)` adds every field of the object `more` as an attribute, `(name: value) if condition` adds one only when the condition holds, and a computed key `(expr)` takes attributes too:

```json title="item.json" test="write-attributes" input
{ "tag": "item", "attrs": { "id": "7", "lang": "en" }, "draft": true }
```

```lina title="item.lina" test="write-attributes"
output application/xml writeDeclaration=false
---
{
  (payload.tag) @((payload.attrs), (draft: true) if payload.draft): "Pen"
}
```

```xml title="Output" test="write-attributes" output
<item id="7" lang="en" draft="true">Pen</item>
```

The writer never produces malformed XML: a key that is not a valid XML name, or a character XML does not allow, is an error rather than broken output. The output is namespace-correct too: a key with a prefix but no namespace, such as `"soap:Envelope"` read from JSON, needs that prefix bound by an `xmlns:soap` attribute on it or an ancestor, and is an error otherwise. Prefer a namespace declared with `ns`.

### Writer properties

| Property | Values | Default | Meaning |
| --- | --- | --- | --- |
| `indent` | Boolean | `true` | Put each element on its own line, indented two spaces per level. Inside an element with mixed content (text next to child elements) nothing is indented, so the text stays as it is. |
| `writeDeclaration` | Boolean | `true` | Start with `<?xml version='1.0' encoding='UTF-8'?>`. |
| `doubleQuoteInDeclaration` | Boolean | `false` | Use double quotes in the declaration. |
| `encoding` | charset name | `UTF-8` | The output encoding, also named in the declaration. Characters it cannot represent become character references. |
| `skipNullOn` | `"elements"`, `"attributes"`, `"everywhere"` | none | Leave out null elements, null attributes, or both. |
| `writeNilOnNull` | Boolean | `false` | Write null elements with `xsi:nil="true"`. |
| `inlineCloseOn` | `"empty"`, `"none"` | `"empty"` | `"empty"` writes an empty element as `<a/>`, `"none"` as `<a></a>`. |
| `defaultNamespace` | URI | | A default namespace for every element without one. |
| `escapeGT` | Boolean | `false` | Escape every `>`, in text and attribute values. `&` and `<` are always escaped, and `>` by default where it could end `]]>`. |
| `escapeCR` | Boolean | `true` | Escape carriage returns in text as character references, so they read back; a reader turns a raw one into a line feed. `false` writes them raw. Attribute values always escape them. |
| `onInvalidChar` | `"error"`, `"ignore"`, `"base64"` | `"error"` | What to do with characters XML does not allow in text: fail, drop them, or write the whole text as base64. |
| `deferred` | Boolean | `false` | On the command line, write the output while the input is still being read, when the script streams. |

Text and attribute values are escaped by one rule, whatever the encoding: `&` and `<` always, `>` as described for `escapeGT`, and the control characters U+007F to U+009F and every character the encoding cannot represent as character references (`&#x85;`, `&#x141;`). Attribute values also escape `"`, tab, newline and carriage return.

### Repeated elements from an array

An array value repeats its key, which is the usual way to build a list of elements:

```json title="people.json" test="list" input
[{ "id": "c1", "name": "Ada" }, { "id": "c2", "name": "Grace" }]
```

```lina title="people.lina" test="list"
output application/xml
---
{
  people: {
    person: payload map (person) -> { name: person.name }
  }
}
```

```xml title="Output" test="list" output
<?xml version='1.0' encoding='UTF-8'?>
<people>
  <person>
    <name>Ada</name>
  </person>
  <person>
    <name>Grace</name>
  </person>
</people>
```

## Next steps

- [Selectors](/lina/guide/selectors/): `.@name`, `.*name`, `..name` and namespace selectors.
- [Metadata](/lina/guide/metadata/): `cdata`, `docType` and other metadata the reader attaches.
- [JSON](/lina/formats/json/): turning XML into JSON and back.
