// The content of the home page. The browser engine test runs every script here and compares the results.
import { data, workspace } from "./workspace.mjs";
import { library } from "../../scripts/library.mjs";

/**
 * How the values of each example get into its output, step by step. A mark is a piece of
 * source text and, if it is not the first match, its zero-based occurrence.
 * A move without `from` starts in the script; one without `to` ends there.
 */
export const mappings = {
  warehouse: [
    { note: "`filter` drops the item with quantity 0.", moves: [
      { from: ["2",1], via: ["i.qty > 0"] },
      { from: ["0",3], via: ["i.qty > 0"], refuse: ['{ "sku": "GSK-04", "qty": 0, "price": 4.20 }'] },
      { from: ["1",3], via: ["i.qty > 0"] },
    ] },
    { note: "The field names become the CSV header.", moves: [
      { via: ["order"], to: ["order"] },
      { via: ["sku"], to: ["sku"] },
      { via: ["total"], to: ["total"] },
    ] },
    { note: "`map` turns each remaining item into a row. The total is quantity × price.", moves: [
      { from: ["SO-1042"], via: ["payload.id"], to: ["SO-1042"] },
      { from: ["VLV-10"], via: ["i.sku"], to: ["VLV-10"] },
      { from: ["12.75"], via: ["i.qty * i.price"], to: ["25.5"] },
      { from: ["SO-1042"], via: ["payload.id"], to: ["SO-1042",1] },
      { from: ["PMP-88"], via: ["i.sku"], to: ["PMP-88"] },
      { from: ["45.00"], via: ["i.qty * i.price"], to: ["45"] },
    ] },
  ],
  erp: [
    { note: "`@(…)` writes the order number as an XML attribute.", moves: [
      { from: ["SO-1042"], via: ["@(id: payload.id)"], to: ["SO-1042"] },
    ] },
    { note: "`capitalize` starts each word of the name with a capital letter.", moves: [
      { from: ["nordic freight"], via: ["capitalize(payload.customer)"], to: ["Nordic Freight"] },
    ] },
    { note: "`map` turns each item into a line element.", moves: [
      { from: ["VLV-10"], via: ["@(sku: i.sku)"], to: ["VLV-10"] },
      { from: ["2",1], via: ["i.qty"], to: ["2",1] },
      { from: ["GSK-04"], via: ["@(sku: i.sku)"], to: ["GSK-04"] },
      { from: ["PMP-88"], via: ["@(sku: i.sku)"], to: ["PMP-88"] },
    ] },
  ],
  stock: [
    { note: "CSV cells are text, so `as Number` converts the stock before the comparison.", moves: [
      { from: ["14"], via: ["(row.stock as Number) > 0"] },
      { from: ["0",2], via: ["(row.stock as Number) > 0"], refuse: ["GSK-04,0"] },
      { from: ["6"], via: ["(row.stock as Number) > 0"] },
    ] },
    { note: "`map` turns each remaining row into an object.", moves: [
      { from: ["VLV-10"], via: ["row.sku"], to: ["VLV-10"] },
      { from: ["PMP-88"], via: ["row.sku"], to: ["PMP-88"] },
    ] },
    { note: "In the JSON output, `available` is a number.", moves: [
      { from: ["14"], via: ["row.stock as Number",1], to: ["14"] },
      { from: ["6"], via: ["row.stock as Number",1], to: ["6"] },
    ] },
  ],
};

const typed = `type Item = {
  sku: String, qty: Number,
  price?: Number
}
input payload: {
  id: String, items: Array<Item>
}
output application/csv
---
payload.items map (i) -> {
  order: payload.id,
  sku: i.sku,
  total: i.qty * i.price
}`;
const order = data("payload",`{
  "id": "SO-1042",
  "items": [
    { "sku": "VLV-10", "qty": 2, "price": 12.75 },
    { "sku": "PMP-88", "qty": "one", "price": 45.00 }
  ]
}`);
/** The first error is in the script. Once it is fixed, the data has the second one. */
export const mistakes = {
  script: typed, cause: "price?: Number", flaw: "i.qty * i.price", repair: "i.qty * (i.price default 0)",
  check: { project: workspace(typed,[order],[],"warehouse.lina"), error: `error[LC017]: \`*\` cannot be applied to \`Number\` and \`Number | Null\`: it fails for \`Number\` and \`Null\`
 --> warehouse.lina:13:10
   |
13 |   total: i.qty * i.price
   |          ^^^^^^^^^^^^^^^` },
  run: { project: workspace(typed.replace("i.qty * i.price","i.qty * (i.price default 0)"),[order],[],"warehouse.lina"), error: `error[LI006]: \`payload.items[1].qty\`: expected Number, got "one"
  = help: the input's format has typed values, so its text is not read as Number; the data must hold a Number here` },
  /** What the run writes once the data is right, too. */
  done: { project: workspace(typed.replace("i.qty * i.price","i.qty * (i.price default 0)"),[data("payload",order.text.replace('"one"',"1"))],[],"warehouse.lina"),
    expected: "order,sku,total\nSO-1042,VLV-10,25.5\nSO-1042,PMP-88,45" },
  order: order.text,
};

const lines = data("payload", [{ order: "SO-1042", sku: "VLV-10", qty: 2 }, { order: "SO-1042", sku: "PMP-88", qty: 1 }]);
const write = (mime, body = "payload", files = []) => workspace(`output ${mime}\n---\n${body}`, [lines], files);

/** Bytes as a table of hexadecimal numbers and readable characters, as far as `rows` go. */
export function dump(bytes, rows = Infinity) {
  const table = [], width = 10;
  for (let i = 0; i < bytes.length && table.length < rows; i += width) {
    const part = [...bytes.slice(i,i+width)];
    const hex = part.map(byte => byte.toString(16).padStart(2,"0")).join(" ").padEnd(width*3-1);
    table.push(`${hex}  ${part.map(byte => byte > 32 && byte < 127 ? String.fromCharCode(byte) : "·").join("")}`);
  }
  if (table.length*width < bytes.length) table.push(`… ${bytes.length} bytes`);
  return table.join("\n");
}

const record = JSON.stringify({ type: "record", name: "Line", fields: [
  { name: "order", type: "string" }, { name: "sku", type: "string" }, { name: "qty", type: "int" },
] });
const layout = `form: FIXEDWIDTH
values:
  - { name: order, length: 10 }
  - { name: sku, length: 9 }
  - { name: qty, type: Integer, length: 5 }
`;

const { files: [descriptor] } = library().find(sample => sample.id === "protobuf").project;

/**
 * The same order lines in every format. Binary results show their bytes, up to `rows`
 * lines of them. A workbook shows its cells instead.
 */
export const formats = [
  { id: "json", name: "JSON", lang: "json", project: write("application/json"), expected: `[
  {
    "order": "SO-1042",
    "sku": "VLV-10",
    "qty": 2
  },
  {
    "order": "SO-1042",
    "sku": "PMP-88",
    "qty": 1
  }
]` },
  { id: "xml", name: "XML", lang: "xml", project: write("application/xml", `{ lines: {
  (payload map (l) -> { line @((l)): null })
} }`), expected: `<?xml version='1.0' encoding='UTF-8'?>
<lines>
  <line order="SO-1042" sku="VLV-10" qty="2"/>
  <line order="SO-1042" sku="PMP-88" qty="1"/>
</lines>` },
  { id: "csv", name: "CSV", lang: "csv", project: write("application/csv"), expected: "order,sku,qty\nSO-1042,VLV-10,2\nSO-1042,PMP-88,1" },
  { id: "yaml", name: "YAML", lang: "yaml", project: write("application/yaml"), expected: `%YAML 1.2
---
- order: SO-1042
  sku: VLV-10
  qty: 2
- order: SO-1042
  sku: PMP-88
  qty: 1` },
  { id: "ndjson", name: "NDJSON", lang: "json", project: write("application/x-ndjson"), expected: `{"order":"SO-1042","sku":"VLV-10","qty":2}
{"order":"SO-1042","sku":"PMP-88","qty":1}` },
  { id: "excel", name: "Excel", project: write("application/xlsx", "{ Orders: payload }"), sheet: "Orders",
    expected: [["order","sku","qty"],["SO-1042","VLV-10",2],["SO-1042","PMP-88",1]] },
  { id: "avro", name: "Avro", lang: "text", rows: 7, project: write('application/avro schemaUrl="line.avsc"', "payload", [{ name: "line.avsc", text: record }]), expected: `4f 62 6a 01 04 14 61 76 72 6f  Obj···avro
2e 63 6f 64 65 63 08 6e 75 6c  .codec·nul
6c 16 61 76 72 6f 2e 73 63 68  l·avro.sch
65 6d 61 8c 02 7b 22 74 79 70  ema··{"typ
65 22 3a 22 72 65 63 6f 72 64  e":"record
22 2c 22 6e 61 6d 65 22 3a 22  ","name":"
4c 69 6e 65 22 2c 22 66 69 65  Line","fie
… 236 bytes` },
  { id: "protobuf", name: "Protobuf", lang: "text", rows: 7, project: write('application/protobuf descriptorUrl="shop.desc", messageType="shop.Order"', `{
  id: 1042,
  lines: payload map (l) ->
    { sku: l.sku, quantity: l.qty }
}`, [descriptor]), expected: `08 92 08 22 0a 0a 06 56 4c 56  ···"···VLV
2d 31 30 10 02 22 0a 0a 06 50  -10··"···P
4d 50 2d 38 38 10 01           MP-88··` },
  { id: "flatfile", name: "Flat files", lang: "text", project: write('application/flatfile schemaPath="order.ffd"', "payload", [{ name: "order.ffd", text: layout }]),
    expected: "SO-1042   VLV-10   00002\nSO-1042   PMP-88   00001" },
  { id: "text", name: "Text", lang: "text", project: write("text/plain", '(payload map (l) -> "$(l.qty) × $(l.sku)")\n  joinBy "\\n"'), expected: "2 × VLV-10\n1 × PMP-88" },
  { id: "properties", name: "Properties", lang: "text", project: write("text/x-java-properties", "{\n  (payload map (l) -> { (l.sku): l.qty })\n}"), expected: "VLV-10=2\nPMP-88=1" },
  { id: "urlencoded", name: "URL-encoded", lang: "text", project: write("application/x-www-form-urlencoded", "{\n  order: payload[0].order,\n  sku: payload.sku\n}"), expected: "order=SO-1042&sku=VLV-10&sku=PMP-88" },
  { id: "multipart", name: "Multipart", lang: "text", project: write('multipart/form-data boundary="lina"', `{ parts: { order: {
  headers: { "Content-Type": "text/csv" },
  content: payload
} } }`), expected: `--lina
Content-Type: text/csv
Content-Disposition: form-data; name="order"

order,sku,qty
SO-1042,VLV-10,2
SO-1042,PMP-88,1

--lina--` },
  { id: "binary", name: "Binary", lang: "text", rows: 7, project: write("application/octet-stream", "payload[0].order as Binary"), expected: `53 4f 2d 31 30 34 32           SO-1042` },
  // What JSON doesn't have: attributes, repeated keys, metadata, dates and periods.
  { id: "lina", name: "DataWeave", lang: "lina", project: write("application/dw", `{ (payload map (l) -> {
  line @(order: l.order): {
    sku: l.sku,
    qty: l.qty as Number {unit: "pcs"},
    due: |2026-12-31|,
    lead: |P7D|
  }
}) }`), expected: `{
  line @(order: "SO-1042"): {
    sku: "VLV-10",
    qty: 2 as Number {unit: "pcs"},
    due: |2026-12-31|,
    lead: |P7D|
  },
  line @(order: "SO-1042"): {
    sku: "PMP-88",
    qty: 1 as Number {unit: "pcs"},
    due: |2026-12-31|,
    lead: |P7D|
  }
}` },
];

export const localScript = '["SO", "1042"] joinBy "-"';
export const cli = { name: "Command line", page: "/tools/cli/" };

export const platforms = [
  { name: "MuleSoft", runtime: "Mule 4.9+", detail: "mule-lina-connector", page: "/embedding/mulesoft/",
    lang: "xml", text: `<lina:transform
  config-ref="Lina_Config"
  scriptResource="lina/order.lina"/>` },
  { name: "Apache Camel", runtime: "Apache Camel 4", detail: "camel-lina, camel-quarkus-lina", page: "/embedding/camel/",
    lang: "java", text: `from("direct:order")
  .to("lina:classpath:transforms/order.lina");` },
  { name: "Spring Boot", runtime: "Spring Boot 4", detail: "lina-spring-boot-starter", page: "/embedding/spring-boot/",
    lang: "java", text: `scripts.run("classpath:transforms/order.lina",
  LinaInput.json(body)).text();` },
  { name: "n8n", runtime: "Self-hosted n8n 2", detail: "Lina Transform", page: "/embedding/n8n/",
    lang: "lina", text: `payload.items map (line) -> {
  Product: line.sku, RequestedQuantity: line.qty
}` },
];

export const guides = [cli, ...platforms];
