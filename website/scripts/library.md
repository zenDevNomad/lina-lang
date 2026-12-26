<!-- The scripts, inputs and files of the playground examples in library.mjs. `npm run test:examples` runs them with the CLI. -->

## Unpack a properties file

```properties title="app.properties" test="properties" input
# connection settings
db.host = db.internal
db.port = 5432
greeting = Hello,\
           world
feature.beta: true
```

```lina title="config.lina" test="properties"
output application/json
---
{
  url: `postgres://${payload."db.host"}:${payload."db.port"}`,
  greeting: payload.greeting,
  beta: payload."feature.beta" as Boolean
}
```

```json title="Output" test="properties" output
{
  "url": "postgres://db.internal:5432",
  "greeting": "Hello,world",
  "beta": true
}
```

## Keep a date as a date

```lina title="in.lina" test="lina-literals" input
{ id: 7, due: |2026-11-01| }
```

```lina title="read.lina" test="lina-literals"
input payload application/lina
output application/json
---
{ id: payload.id, day: payload.due.day }
```

```json title="Output" test="lina-literals" output
{
  "id": 7,
  "day": 1
}
```

## Inspect a few bytes

```text title="token.bin" test="binary" input
lina
```

```lina title="encode.lina" test="binary"
output application/json
---
{
  type: typeOf(payload),
  base64: toBase64(payload),
  hex: toHex(payload)
}
```

```json title="Output" test="binary" output
{
  "type": "Binary",
  "base64": "bGluYQo=",
  "hex": "6C696E610A"
}
```

## Compare sales regions

```json title="sales.json" test="group-and-aggregate" input
[
  { "id": 1, "region": "north", "rep": "Aiko", "amount": 1200 },
  { "id": 2, "region": "south", "rep": "Bruno", "amount": 340.5 },
  { "id": 3, "region": "north", "rep": "Chloé", "amount": 860 },
  { "id": 4, "region": "west", "rep": "Dario", "amount": 99.9 },
  { "id": 5, "region": "south", "rep": "Bruno", "amount": 1500 }
]
```

```lina title="summary.lina" test="group-and-aggregate"
output application/json
var byRegion = payload groupBy (sale) -> sale.region
---
byRegion pluck (sales, region) -> {
  region: region,
  count: sizeOf(sales),
  revenue: sum(sales map (sale) -> sale.amount),
  average: avg(sales map (sale) -> sale.amount),
  largest: (sales maxBy (sale) -> sale.amount).id
}
```

```json title="Output" test="group-and-aggregate" output
[
  {
    "region": "north",
    "count": 2,
    "revenue": 2060,
    "average": 1030,
    "largest": 1
  },
  {
    "region": "south",
    "count": 2,
    "revenue": 1840.5,
    "average": 920.25,
    "largest": 5
  },
  {
    "region": "west",
    "count": 1,
    "revenue": 99.9,
    "average": 99.9,
    "largest": 4
  }
]
```

## Look up customers

```json title="invoices.json" test="join-two-inputs" input
[
  { "invoice": "INV-301", "customerId": "C-7", "total": 480 },
  { "invoice": "INV-302", "customerId": "C-2", "total": 125.4 },
  { "invoice": "INV-303", "customerId": "C-9", "total": 60 }
]
```

```json title="customers.json" test="join-two-inputs" input="customers"
[
  { "id": "C-2", "name": "Nordlicht GmbH", "country": "DE" },
  { "id": "C-7", "name": "Ferreira & Filhos", "country": "PT" }
]
```

```lina title="enrich.lina" test="join-two-inputs"
output application/json
var byId = indexBy(customers, (customer) -> customer.id)
---
payload map (invoice) -> {
  invoice: invoice.invoice,
  total: invoice.total,
  customer: byId[invoice.customerId].name ?? "unknown",
  country: byId[invoice.customerId].country
}
```

```json title="Output" test="join-two-inputs" output
[
  {
    "invoice": "INV-301",
    "total": 480,
    "customer": "Ferreira & Filhos",
    "country": "PT"
  },
  {
    "invoice": "INV-302",
    "total": 125.4,
    "customer": "Nordlicht GmbH",
    "country": "DE"
  },
  {
    "invoice": "INV-303",
    "total": 60,
    "customer": "unknown",
    "country": null
  }
]
```

## Clean a mailing list

```json title="signups.json" test="deduplicate" input
[
  { "email": "lea.brandt@example.org", "source": "newsletter" },
  { "email": "kofi@example.net", "source": "webinar" },
  { "email": "Lea.Brandt@example.org", "source": "trade-fair" },
  { "email": "kofi@example.net", "source": "newsletter" }
]
```

```lina title="dedupe.lina" test="deduplicate"
output application/json
---
payload distinctBy (signup) -> lower(signup.email)
```

```json title="Output" test="deduplicate" output
[
  {
    "email": "lea.brandt@example.org",
    "source": "newsletter"
  },
  {
    "email": "kofi@example.net",
    "source": "webinar"
  }
]
```

## Pack one row per item

```json title="orders.json" test="flatten-nested-arrays" input
[
  {
    "orderNo": "SO-1001",
    "warehouse": "HAM",
    "lines": [
      { "sku": "BOLT-M8", "qty": 200 },
      { "sku": "NUT-M8", "qty": 200 }
    ]
  },
  {
    "orderNo": "SO-1002",
    "warehouse": "MUC",
    "lines": [
      { "sku": "WASHER-8", "qty": 50 }
    ]
  }
]
```

```lina title="lines.lina" test="flatten-nested-arrays"
output application/json
---
payload flatMap (order) ->
  order.lines map (line) -> {
    orderNo: order.orderNo,
    warehouse: order.warehouse,
    sku: line.sku,
    qty: line.qty
  }
```

```json title="Output" test="flatten-nested-arrays" output
[
  {
    "orderNo": "SO-1001",
    "warehouse": "HAM",
    "sku": "BOLT-M8",
    "qty": 200
  },
  {
    "orderNo": "SO-1001",
    "warehouse": "HAM",
    "sku": "NUT-M8",
    "qty": 200
  },
  {
    "orderNo": "SO-1002",
    "warehouse": "MUC",
    "sku": "WASHER-8",
    "qty": 50
  }
]
```

## Pivot a sales report

```json title="units.json" test="pivot" input
[
  { "month": "2025-01", "product": "espresso", "units": 410 },
  { "month": "2025-01", "product": "filter", "units": 220 },
  { "month": "2025-02", "product": "espresso", "units": 385 },
  { "month": "2025-02", "product": "filter", "units": 260 },
  { "month": "2025-02", "product": "decaf", "units": 40 }
]
```

```lina title="pivot.lina" test="pivot"
output application/csv
var products = payload map ((row) -> row.product) distinctBy ((product) -> product)
---
payload groupBy ((row) -> row.month) pluck (rows, month) -> {
  month: month,
  (products map (product) -> {
    (product): (rows firstWith ((row) -> row.product == product)).units ?? 0
  })
}
```

```csv title="Output" test="pivot" output
month,espresso,filter,decaf
2025-01,410,220,0
2025-02,385,260,40
```

## Apply nested settings

```json title="defaults.json" test="merge-objects-deeply" input
{
  "timeoutMs": 5000,
  "retry": { "attempts": 3, "backoffMs": 200 },
  "tags": ["base"]
}
```

```json title="production.json" test="merge-objects-deeply" input="overrides"
{
  "retry": { "attempts": 5 },
  "tags": ["eu"],
  "region": "eu-central"
}
```

```lina title="effective.lina" test="merge-objects-deeply"
output application/json
---
deepMerge(payload, overrides)
```

```json title="Output" test="merge-objects-deeply" output
{
  "timeoutMs": 5000,
  "retry": {
    "backoffMs": 200,
    "attempts": 5
  },
  "tags": [
    "eu"
  ],
  "region": "eu-central"
}
```

## Omit optional fields

```lina test="null-handling"
output application/json
---
{
  customer: payload.customer.name,
  (express: true) if payload.priority == "high",
  (giftNote: payload.note) if payload.note != null
}
```

```json title="order.json" test="null-handling" input
{ "customer": { "name": "Ana Ruiz" }, "priority": "high", "note": null }
```

```json title="Output" test="null-handling" output
{
  "customer": "Ana Ruiz",
  "express": true
}
```

## Move a customer

```json title="order.json" test="objects-and-arrays" input
{
  "id": 7,
  "customer": { "name": "Ada", "address": { "city": "Leeds" } },
  "lines": [{ "sku": "P1", "qty": 2 }, { "sku": "P2", "qty": 0 }],
  "status": "pending"
}
```

```lina test="objects-and-arrays"
output application/json
---
{
  moved: payload with { customer.address.city: "York", note: "checked" },
  queued: payload update {
    s at .status if s == "pending" -> "queued",
    q at .lines[*].qty -> max([q, 1])
  }
}
```

```json title="Output" test="objects-and-arrays" output
{
  "moved": {
    "id": 7,
    "customer": {
      "name": "Ada",
      "address": {
        "city": "York"
      }
    },
    "lines": [
      {
        "sku": "P1",
        "qty": 2
      },
      {
        "sku": "P2",
        "qty": 0
      }
    ],
    "status": "pending",
    "note": "checked"
  },
  "queued": {
    "id": 7,
    "customer": {
      "name": "Ada",
      "address": {
        "city": "Leeds"
      }
    },
    "lines": [
      {
        "sku": "P1",
        "qty": 2
      },
      {
        "sku": "P2",
        "qty": 1
      }
    ],
    "status": "queued"
  }
}
```

## Find tickets in a quarter

```json title="tickets.json" test="filter-by-date-range" input
[
  { "id": "T-881", "opened": "2024-12-30T16:05:00Z", "priority": "high" },
  { "id": "T-902", "opened": "2025-01-07T08:41:00Z", "priority": "low" },
  { "id": "T-955", "opened": "2025-03-31T23:10:00Z", "priority": "high" },
  { "id": "T-990", "opened": "2025-04-01T00:02:00Z", "priority": "medium" }
]
```

```lina title="quarter.lina" test="filter-by-date-range"
output application/json
var startDay = "2025-01-01" as Date
var endDay = "2025-03-31" as Date
var inRange = (day: Date) -> day >= startDay && day <= endDay
---
payload filter (ticket) -> inRange(ticket.opened as DateTime as Date)
```

```json title="Output" test="filter-by-date-range" output
[
  {
    "id": "T-902",
    "opened": "2025-01-07T08:41:00Z",
    "priority": "low"
  },
  {
    "id": "T-955",
    "opened": "2025-03-31T23:10:00Z",
    "priority": "high"
  }
]
```

## Carry extra context

```lina test="metadata"
output application/json
var price = 19.99 <~ { currency: "EUR", "source-system": "erp" }
---
{
  value: price,
  all: price.^,
  currency: price.^currency,
  system: price.^"source-system",
  missing: price.^tax,
  plainIsEmpty: isEmpty("text".^)
}
```

```json title="Output" test="metadata" output
{
  "value": 19.99,
  "all": {
    "currency": "EUR",
    "source-system": "erp"
  },
  "currency": "EUR",
  "system": "erp",
  "missing": null,
  "plainIsEmpty": true
}
```

## Unpack an XML invoice

```xml title="invoice.xml" test="xml-namespaces-and-attributes" input
<?xml version="1.0" encoding="UTF-8"?>
<inv:invoice xmlns:inv="urn:example:invoice" number="2025-0042" currency="EUR">
  <inv:line sku="BOLT-M8" qty="200">0.12</inv:line>
  <inv:line sku="NUT-M8" qty="200">0.05</inv:line>
</inv:invoice>
```

```lina title="invoice.lina" test="xml-namespaces-and-attributes"
ns inv urn:example:invoice
output application/json
---
{
  number: payload.inv#invoice.@number,
  currency: payload.inv#invoice.@currency,
  lines: payload.inv#invoice.*inv#line map (line) -> {
    sku: line.@sku,
    qty: line.@qty as Number,
    unitPrice: line as Number
  }
}
```

```json title="Output" test="xml-namespaces-and-attributes" output
{
  "number": "2025-0042",
  "currency": "EUR",
  "lines": [
    {
      "sku": "BOLT-M8",
      "qty": 200,
      "unitPrice": 0.12
    },
    {
      "sku": "NUT-M8",
      "qty": 200,
      "unitPrice": 0.05
    }
  ]
}
```

## Inherit YAML defaults

```yaml title="jobs.yaml" test="yaml" input
defaults: &defaults
  retries: 3
  timeout: 30
nightly:
  <<: *defaults
  timeout: 120
```

```lina title="jobs.lina" test="yaml"
output application/json
---
payload.nightly
```

```json title="Output" test="yaml" output
{
  "retries": 3,
  "timeout": 120
}
```

## Read a search form

```text title="search.urlencoded" test="url-encoded" input
q=desk+lamp&max=40&color=black&color=white&debug
```

```lina title="search.lina" test="url-encoded"
output application/json
---
{
  query: payload.q,
  maxPrice: payload.max as Number,
  colors: payload.*color,
  debug: payload.debug == null
}
```

```json title="Output" test="url-encoded" output
{
  "query": "desk lamp",
  "maxPrice": 40,
  "colors": [
    "black",
    "white"
  ],
  "debug": true
}
```

## Unwrap a form upload

```text title="upload.multipart" test="multipart" input crlf
--lina-boundary
Content-Type: application/json
Content-Disposition: form-data; name="order"

{ "id": "A-17", "items": 2 }
--lina-boundary
Content-Type: text/plain
Content-Disposition: form-data; name="note"

Leave at the door
--lina-boundary--
```

```lina title="upload.lina" test="multipart"
output application/json
---
{
  orderId: payload.parts.order.content.id,
  note: payload.parts.note.content,
  noteType: payload.parts.note.headers."Content-Type"
}
```

```json title="Output" test="multipart" output
{
  "orderId": "A-17",
  "note": "Leave at the door",
  "noteType": "text/plain"
}
```

## Make a workbook

```lina title="round-trip.lina" test="excel"
output application/json
var book = {
  Stock: [
    { sku: "A-001", qty: 7, counted: "2024-05-02" as Date },
    { sku: "B-114", qty: 12, note: "back room" }
  ]
}
---
read(write(book, "application/xlsx"), "application/xlsx")
```

```json title="Output" test="excel" output
{
  "Stock": [
    {
      "sku": "A-001",
      "qty": 7,
      "counted": "2024-05-02",
      "note": null
    },
    {
      "sku": "B-114",
      "qty": 12,
      "counted": null,
      "note": "back room"
    }
  ]
}
```

## Decode fixed-width orders

```yaml title="orders.ffd" test="flat-files" file="orders.ffd"
form: FIXEDWIDTH
values:
  - { name: id, type: Integer, length: 5 }
  - { name: customer, length: 10 }
  - { name: total, type: Decimal, length: 8, format: { implicit: 2 } }
  - { name: shipped, type: Date, length: 8, format: { pattern: "yyyyMMdd" } }
```

```text title="orders.txt" test="flat-files" input
00042Ann       0000125020240305
00043Bartholome0000009920240306
```

```lina title="orders.lina" test="flat-files"
input payload: Any format application/flatfile schemaPath="orders.ffd"
output application/json
---
payload
```

```json title="Output" test="flat-files" output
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

## Round-trip an Avro order

```json title="order.avsc" test="avro" file="order.avsc"
{
  "type": "record",
  "name": "Order",
  "namespace": "shop",
  "fields": [
    {"name": "id", "type": "long"},
    {"name": "note", "type": ["null", "string"], "default": null},
    {"name": "status", "type": {"type": "enum", "name": "Status", "symbols": ["NEW", "PAID"]}},
    {"name": "amount", "type": {"type": "bytes", "logicalType": "decimal", "precision": 9, "scale": 2}},
    {"name": "placed", "type": {"type": "int", "logicalType": "date"}},
    {"name": "tags", "type": {"type": "array", "items": "string"}}
  ]
}
```

```lina title="round-trip.lina" test="avro" args="--path ."
output application/json
var orders = [
  { id: 1, status: "PAID", amount: 12.34, placed: "2024-03-05" as Date, tags: ["gift"] },
  { id: 2, note: "rush", status: "NEW", amount: 5, placed: "2024-03-06" as Date, tags: [] }
]
---
read(write(orders, "application/avro", { schemaUrl: "order.avsc" }), "application/avro")
```

```json title="Output" test="avro" output
[
  {
    "id": 1,
    "note": null,
    "status": "PAID",
    "amount": 12.34,
    "placed": "2024-03-05",
    "tags": [
      "gift"
    ]
  },
  {
    "id": 2,
    "note": "rush",
    "status": "NEW",
    "amount": 5,
    "placed": "2024-03-06",
    "tags": []
  }
]
```

## Parse a text log

```text title="app.txt" test="parse-text-lines" input
2025-05-01 10:00:00 [INFO] Server started on port 8080
2025-05-01 10:02:17 [WARN] Slow query: 1840 ms

garbage line
2025-05-01 10:05:42 [ERROR] Payment gateway timeout
```

```lina title="log.lina" test="parse-text-lines"
output application/json
var pattern = /^(\S+) (\S+) \[(\w+)\] (.*)$/
var parse = (line) -> match (line) {
  m matches pattern -> { date: m[1], time: m[2], level: lower(m[3]), message: m[4] },
  _ -> { unparsed: line }
}
---
lines(payload) filter ((line) -> !isBlank(line)) map ((line) -> parse(line))
```

```json title="Output" test="parse-text-lines" output
[
  {
    "date": "2025-05-01",
    "time": "10:00:00",
    "level": "info",
    "message": "Server started on port 8080"
  },
  {
    "date": "2025-05-01",
    "time": "10:02:17",
    "level": "warn",
    "message": "Slow query: 1840 ms"
  },
  {
    "unparsed": "garbage line"
  },
  {
    "date": "2025-05-01",
    "time": "10:05:42",
    "level": "error",
    "message": "Payment gateway timeout"
  }
]
```

## Match mixed values

```lina test="conditionals-and-matching"
output application/json
var describe = (value) -> match (value) {
  null -> "nothing",
  0 -> "zero",
  n: Number -> if (n < 0) "negative" else "positive",
  "" -> "empty text",
  s: String -> `text of ${sizeOf(s)} characters`,
  [first, second] -> `a pair starting with ${first}`,
  { sku, qty } -> `${qty} x ${sku}`,
  _ -> "something else"
}
---
payload map (value) -> describe(value)
```

```json title="values.json" test="conditionals-and-matching" input
[null, 0, -4, 9, "", "pen", [1, 2], { "sku": "PEN-01", "qty": 3 }, true]
```

```json title="Output" test="conditionals-and-matching" output
[
  "nothing",
  "zero",
  "negative",
  "positive",
  "empty text",
  "text of 3 characters",
  "a pair starting with 1",
  "3 x PEN-01",
  "something else"
]
```

## Recover from a bad price

```lina test="errors-and-debugging"
import Runtime from "lina::Runtime"
output application/json
var parsePrice = (text) -> Runtime.orElse(Runtime.try(() -> text as Number), () -> null)
var attempt = Runtime.try(() -> "12a" as Number)
---
{
  prices: ["19.90", "n/a", "7"] map (text) -> parsePrice(text),
  failed: !attempt.success,
  kind: attempt.error.kind,
  message: attempt.error.message
}
```

```json title="Output" test="errors-and-debugging" output
{
  "prices": [
    19.9,
    null,
    7
  ],
  "failed": true,
  "kind": "InvalidNumber",
  "message": "cannot convert String `\"12a\"` to Number"
}
```

## Calculate due dates

```lina test="numbers-dates-periods"
import Periods from "lina::core::Periods"
output application/json
---
{
  dueDate: ("2024-01-31" as Date) + Periods.months(1),
  reminder: ("2024-03-15" as Date) + Periods.days(10),
  lastYear: ("2024-02-27" as Date) - "P1Y2M" as Period,
  shift: ("2024-03-10T18:00:00Z" as DateTime) - ("2024-03-10T14:30:00Z" as DateTime),
  meeting: Periods.duration({ hours: 1, minutes: 30 }),
  tenure: Periods.between("2024-12-24" as Date, "2024-01-01" as Date)
}
```

```json title="Output" test="numbers-dates-periods" output
{
  "dueDate": "2024-02-29",
  "reminder": "2024-03-25",
  "lastYear": "2022-12-27",
  "shift": "PT3H30M",
  "meeting": "PT1H30M",
  "tenure": "P11M23D"
}
```

## Reuse a typed function

```lina test="types-and-schemas"
type Page<T> = { items: Array<T>, next?: String }
var firstOr = <T>(page: Page<T>, fallback: T): T -> page.items[0] ?? fallback
output application/json indent=false
---
[{ items: [1, 2] } is Page<Number>, firstOr({ items: [] }, "none"), { a: 1, b: 2 } is Dictionary<Number>]
```

```json title="Output" test="types-and-schemas" output
[true,"none",true]
```

## Check an order contract

```json title="order.schema.json" test="validate-against-a-schema" file="order.schema.json"
{
  "type": "object",
  "required": ["orderId", "items"],
  "properties": {
    "orderId": { "type": "string" },
    "express": { "type": "boolean" },
    "items": {
      "type": "array",
      "items": {
        "type": "object",
        "required": ["sku", "qty"],
        "properties": {
          "sku": { "type": "string" },
          "qty": { "type": "integer", "minimum": 1 }
        }
      }
    }
  }
}
```

```lina title="units.lina" test="validate-against-a-schema"
schema Order from "./order.schema.json" format application/json
input payload schema Order
output application/json
---
{
  id: payload.orderId,
  units: sum(payload.items map (item) -> item.qty)
}
```

```json title="order.json" test="validate-against-a-schema" input
{ "orderId": "SO-1001", "items": [{ "sku": "BOLT-M8", "qty": 200 }, { "sku": "NUT-M8", "qty": 150 }] }
```

```json title="Output" test="validate-against-a-schema" output
{
  "id": "SO-1001",
  "units": 350
}
```
