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
    { note: "map writes one row per item, with exact decimal totals.", moves: [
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
    { note: "capitalize cleans up the customer’s name.", moves: [
      { from: ["nordic freight"], via: ["capitalize(payload.customer)"], to: ["Nordic Freight"] },
    ] },
    { note: "Every item becomes a line element of its own.", moves: [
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
    { note: "map keeps the two fields that the web shop needs.", moves: [
      { from: ["VLV-10"], via: ["row.sku"], to: ["VLV-10"] },
      { from: ["14"], via: ["row.stock as Number",1], to: ["14"] },
      { from: ["PMP-88"], via: ["row.sku"], to: ["PMP-88"] },
      { from: ["6"], via: ["row.stock as Number",1], to: ["6"] },
    ] },
  ] },
};

const lines = data("payload", [{ order: "SO-1042", sku: "VLV-10", qty: 2 }, { order: "SO-1042", sku: "PMP-88", qty: 1 }]);
const write = (mime, body = "payload") => workspace(`output ${mime}\n---\n${body}`, [lines]);

/** The same order lines for four systems, each in the format that it reads. */
export const shapes = [
  { id: "xml", system: "ERP", lang: "xml", project: write("application/xml writeDeclaration=false", `{ lines: {
  (payload map (l) -> { line: l })
} }`), expected: `<lines>
  <line>
    <order>SO-1042</order>
    <sku>VLV-10</sku>
    <qty>2</qty>
  </line>
  <line>
    <order>SO-1042</order>
    <sku>PMP-88</sku>
    <qty>1</qty>
  </line>
</lines>` },
  { id: "csv", system: "Warehouse", lang: "csv", project: write("application/csv"), expected: "order,sku,qty\nSO-1042,VLV-10,2\nSO-1042,PMP-88,1" },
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
  { id: "ndjson", system: "Event log", lang: "json", project: write("application/x-ndjson"), expected: `{"order":"SO-1042","sku":"VLV-10","qty":2}
{"order":"SO-1042","sku":"PMP-88","qty":1}` },
];

/** Every data format: its name and its page. */
export const formats = {
  json: ["JSON", "json"], xml: ["XML", "xml"], csv: ["CSV", "csv"], yaml: ["YAML", "yaml"],
  ndjson: ["NDJSON", "ndjson"], excel: ["Excel", "excel"], avro: ["Avro", "avro"],
  protobuf: ["Protobuf", "protobuf"], flatfile: ["Flat files", "flat-files"], text: ["Text", "text"],
  properties: ["Properties", "properties"], urlencoded: ["URL-encoded", "url-encoded"],
  multipart: ["Multipart", "multipart"], binary: ["Binary", "binary"], lina: ["Lina", "lina-literals"],
};

/** Runtimes on the split-flap board, from the table in the embedding overview. */
export const hosts = [
  ["Rust", "1.95+", "ralsr-lina", "rust"],
  ["Java", "25+", "de.ralsr.lina:lina-java", "java"],
  ["Spring Boot", "4", "lina-spring-boot-starter", "spring-boot"],
  ["Quarkus", "3", "quarkus-lina", "quarkus"],
  ["Apache Camel", "4", "camel-lina", "camel"],
  ["MuleSoft", "4.9+", "mule-lina-connector", "mulesoft"],
  ["Node.js", "18+", "@ralsr/lina", "nodejs"],
  ["Python", "3.9+", "ralsr-lina", "python"],
  ["C ABI", "any", "lina.h", "c"],
  ["WebAssembly", "any", "lina-wasm", "webassembly"],
];

/** The size of tests/corpus, rounded down. site.test.mjs counts the cases. */
export const cases = 48500;
