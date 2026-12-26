// The content behind the animated sections of the home page. The browser
// engine test runs every script here and compares the result.
import { data, workspace } from "./workspace.mjs";

/**
 * How each value travels in the "One small script" section. A mark is a piece of
 * source text and, if it is not the first match, its zero-based occurrence.
 * A move without `from` starts in the script; one without `to` ends there.
 */
export const journeys = {
  warehouse: { from: "Web shop", to: "Warehouse", steps: [
    { note: "The field names become the CSV header.", moves: [
      { via: ["order"], to: ["order"] },
      { via: ["sku"], to: ["sku"] },
      { via: ["total"], to: ["total"] },
    ] },
    { note: "filter drops the item with quantity 0.", moves: [
      { from: ["2",1], via: ["i.qty > 0"] },
      { from: ["0",3], via: ["i.qty > 0"], refuse: ['{ "sku": "GSK-04", "qty": 0, "price": 4.20 }'] },
      { from: ["1",3], via: ["i.qty > 0"] },
    ] },
    { note: "Each remaining item becomes a row. The total is quantity × price.", moves: [
      { from: ["SO-1042"], via: ["payload.id"], to: ["SO-1042"] },
      { from: ["VLV-10"], via: ["i.sku"], to: ["VLV-10"] },
      { from: ["12.75"], via: ["i.qty * i.price"], to: ["25.5"] },
      { from: ["SO-1042"], via: ["payload.id"], to: ["SO-1042",1] },
      { from: ["PMP-88"], via: ["i.sku"], to: ["PMP-88"] },
      { from: ["45.00"], via: ["i.qty * i.price"], to: ["45"] },
    ] },
  ] },
  erp: { from: "Web shop", to: "ERP", steps: [
    { note: "@(…) writes the order number as an XML attribute.", moves: [
      { from: ["SO-1042"], via: ["@(id: payload.id)"], to: ["SO-1042"] },
    ] },
    { note: "capitalize starts each word of the name with a capital letter.", moves: [
      { from: ["nordic freight"], via: ["capitalize(payload.customer)"], to: ["Nordic Freight"] },
    ] },
    { note: "Each item becomes a line element.", moves: [
      { from: ["VLV-10"], via: ["@(sku: i.sku)"], to: ["VLV-10"] },
      { from: ["2",1], via: ["i.qty"], to: ["2",1] },
      { from: ["GSK-04"], via: ["@(sku: i.sku)"], to: ["GSK-04"] },
      { from: ["PMP-88"], via: ["@(sku: i.sku)"], to: ["PMP-88"] },
    ] },
  ] },
  stock: { from: "Warehouse", to: "Web shop", steps: [
    { note: "CSV cells are text, so the stock is converted to a number first.", moves: [
      { from: ["14"], via: ["(row.stock as Number) > 0"] },
      { from: ["0",2], via: ["(row.stock as Number) > 0"], refuse: ["GSK-04,0"] },
      { from: ["6"], via: ["(row.stock as Number) > 0"] },
    ] },
    { note: "map keeps the item number and the stock, as a number.", moves: [
      { from: ["VLV-10"], via: ["row.sku"], to: ["VLV-10"] },
      { from: ["14"], via: ["row.stock as Number",1], to: ["14"] },
      { from: ["PMP-88"], via: ["row.sku"], to: ["PMP-88"] },
      { from: ["6"], via: ["row.stock as Number",1], to: ["6"] },
    ] },
  ] },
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

/**
 * The same order lines for every format, each for a system that could read it. Binary results
 * show their bytes, up to `rows` lines of them. A workbook shows its cells instead.
 */
export const shapes = [
  { id: "json", system: "Web shop", lang: "json", project: write("application/json"), expected: `[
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
  { id: "xml", system: "ERP", lang: "xml", project: write("application/xml writeDeclaration=false", `{ lines: {
  (payload map (l) -> { line @((l)): null })
} }`), expected: `<lines>
  <line order="SO-1042" sku="VLV-10" qty="2"/>
  <line order="SO-1042" sku="PMP-88" qty="1"/>
</lines>` },
  { id: "csv", system: "Warehouse", lang: "csv", project: write("application/csv"), expected: "order,sku,qty\nSO-1042,VLV-10,2\nSO-1042,PMP-88,1" },
  { id: "yaml", system: "Supplier", lang: "yaml", project: write("application/yaml writeDeclaration=false"), expected: `- order: SO-1042
  sku: VLV-10
  qty: 2
- order: SO-1042
  sku: PMP-88
  qty: 1` },
  { id: "ndjson", system: "Event log", lang: "json", project: write("application/x-ndjson"), expected: `{"order":"SO-1042","sku":"VLV-10","qty":2}
{"order":"SO-1042","sku":"PMP-88","qty":1}` },
  { id: "excel", system: "Accounting", project: write("application/xlsx", "{ Orders: payload }"), sheet: "Orders",
    expected: [["order","sku","qty"],["SO-1042","VLV-10",2],["SO-1042","PMP-88",1]] },
  { id: "avro", system: "Data lake", lang: "text", rows: 7, project: write('application/avro schemaUrl="line.avsc"', "payload", [{ name: "line.avsc", text: record }]), expected: `4f 62 6a 01 04 14 61 76 72 6f  Obj···avro
2e 63 6f 64 65 63 08 6e 75 6c  .codec·nul
6c 16 61 76 72 6f 2e 73 63 68  l·avro.sch
65 6d 61 8c 02 7b 22 74 79 70  ema··{"typ
65 22 3a 22 72 65 63 6f 72 64  e":"record
22 2c 22 6e 61 6d 65 22 3a 22  ","name":"
4c 69 6e 65 22 2c 22 66 69 65  Line","fie
… 236 bytes` },
  { id: "protobuf", system: "Shipping", lang: "text", rows: 7, project: write('application/protobuf descriptorUrl="shop.desc", messageType="shop.Order"', `{
  id: 1042,
  lines: payload map (l) ->
    { sku: l.sku, quantity: l.qty }
}`), expected: `08 92 08 22 0a 0a 06 56 4c 56  ···"···VLV
2d 31 30 10 02 22 0a 0a 06 50  -10··"···P
4d 50 2d 38 38 10 01           MP-88··` },
  { id: "flatfile", system: "Mainframe", lang: "text", project: write('application/flatfile schemaPath="order.ffd"', "payload", [{ name: "order.ffd", text: layout }]),
    expected: "SO-1042   VLV-10   00002\nSO-1042   PMP-88   00001" },
  { id: "text", system: "Customer email", lang: "text", project: write("text/plain", '(payload map (l) -> "$(l.qty) × $(l.sku)")\n  joinBy "\\n"'), expected: "2 × VLV-10\n1 × PMP-88" },
  { id: "properties", system: "Java service", lang: "text", project: write("text/x-java-properties", "{\n  (payload map (l) -> { (l.sku): l.qty })\n}"), expected: "VLV-10=2\nPMP-88=1" },
  { id: "urlencoded", system: "Payment", lang: "text", project: write("application/x-www-form-urlencoded", "{\n  order: payload[0].order,\n  sku: payload.sku\n}"), expected: "order=SO-1042&sku=VLV-10&sku=PMP-88" },
  { id: "multipart", system: "Archive", lang: "text", project: write('multipart/form-data boundary="lina"', `{ parts: { order: {
  headers: { "Content-Type": "text/csv" },
  content: payload
} } }`), expected: `--lina
Content-Type: text/csv
Content-Disposition: form-data; name="order"

order,sku,qty
SO-1042,VLV-10,2
SO-1042,PMP-88,1

--lina--` },
  { id: "binary", system: "Label printer", lang: "text", rows: 7, project: write("application/octet-stream", "payload[0].order as Binary"), expected: `53 4f 2d 31 30 34 32           SO-1042` },
  { id: "lina", system: "Test suite", lang: "lina", project: write("application/lina ignoreSchema=true"), expected: `[
  {
    order: "SO-1042",
    sku: "VLV-10",
    qty: 2
  },
  {
    order: "SO-1042",
    sku: "PMP-88",
    qty: 1
  }
]` },
];

/** Every data format: its name and the playground example that reads or writes it. */
export const formats = {
  json: ["JSON", "stock"], xml: ["XML", "erp"], csv: ["CSV", "warehouse"], yaml: ["YAML", "yaml"],
  ndjson: ["NDJSON", "weather"], excel: ["Excel", "excel"], avro: ["Avro", "avro"],
  protobuf: ["Protobuf", "protobuf"], flatfile: ["Flat files", "flat-files"], text: ["Text", "parse-text-lines"],
  properties: ["Properties", "properties"], urlencoded: ["URL-encoded", "url-encoded"],
  multipart: ["Multipart", "multipart"], binary: ["Binary", "binary"], lina: ["Lina", "lina-literals"],
};

/** Where Lina runs: the name, the runtime version, the platforms or package, and the guide. */
export const hosts = [
  ["Command line", "", "macOS, Linux, Windows", "/tools/cli/"],
  ["MuleSoft", "Mule 4.9+", "mule-lina-connector", "/embedding/mulesoft/"],
  ["Quarkus", "3", "quarkus-lina", "/embedding/quarkus/"],
  ["Apache Camel", "4", "camel-lina", "/embedding/camel/"],
];
