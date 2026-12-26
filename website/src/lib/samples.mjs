// Featured examples are shared by the home page, Studio and the command-line downloads.
import { data, workspace } from "./workspace.mjs";

/** One order from a web shop. The home page follows it through the company. */
const order = data("payload", `{
  "id": "SO-1042",
  "customer": "nordic freight",
  "items": [
    { "sku": "VLV-10", "qty": 2, "price": 12.75 },
    { "sku": "GSK-04", "qty": 0, "price": 4.20 },
    { "sku": "PMP-88", "qty": 1, "price": 45.00 }
  ]
}`);

export const parcel = {
  id: "parcel", title: "Convert CSV to JSON", category: "Start here",
  intro: "Read typed rows from a CSV file and write JSON objects.",
  why: "The input type keeps the zeros in 007 and reads grams as a number. The map expression converts each row into a JSON object.",
  try: "Add a row with 008,2000. Then try 750g in the grams column and check which field Lina flags.",
  project: workspace(`type Parcel = {
  id: String, grams: Number
}
input payload: Array<Parcel>
output application/json
---
payload map (p) -> {
  parcelId: p.id,
  weightKg: p.grams / 1000
}`, [data("payload", "id,grams\n007,750", "application/csv")], [], "parcel.lina"),
  expected: [{ parcelId: "007", weightKg: 0.75 }],
};

export const featured = [
  {
    id: "warehouse", title: "Order to warehouse CSV", category: "Start here",
    intro: "The warehouse imports CSV. Give it one row for every item of the order that has to be picked.",
    why: "filter drops the item with quantity 0. map turns each remaining item into an object, and its field names become the CSV header.",
    try: "Set the quantity of GSK-04 to 3. A third row appears with a total of 12.6.",
    project: workspace(`output application/csv
---
(payload.items filter (i) -> i.qty > 0)
map (i) -> {
  order: payload.id,
  sku: i.sku,
  total: i.qty * i.price
}`, [order], [], "warehouse.lina"),
    expected: "order,sku,total\nSO-1042,VLV-10,25.5\nSO-1042,PMP-88,45\n",
  },
  {
    id: "erp", title: "Order to ERP XML", category: "Start here",
    intro: "The ERP system expects XML. Put the order number and the article numbers in attributes.",
    why: "@(…) writes attributes. The parentheses around map expand its result, so every item becomes a line element of its own.",
    try: "Add a price attribute to each line: @(sku: i.sku, price: i.price).",
    project: workspace(`output application/xml writeDeclaration=false
---
{ order @(id: payload.id): {
  customer: capitalize(payload.customer),
  (payload.items map (i) -> {
    line @(sku: i.sku): i.qty
  })
} }`, [order], [], "erp.lina"),
    expected: '<order id="SO-1042">\n  <customer>Nordic Freight</customer>\n  <line sku="VLV-10">2</line>\n  <line sku="GSK-04">0</line>\n  <line sku="PMP-88">1</line>\n</order>',
  },
  {
    id: "stock", title: "Stock CSV to web shop JSON", category: "Start here",
    intro: "The warehouse exports its stock as CSV. The web shop wants JSON, and only the articles it can sell.",
    why: "CSV cells are strings unless you declare types. Convert the stock to a number before comparing it with zero.",
    try: "Set the stock of GSK-04 to 5. It should appear between the other two articles.",
    project: workspace(`output application/json
---
(payload filter (row) ->
  (row.stock as Number) > 0
) map (row) -> {
  sku: row.sku,
  available: row.stock as Number
}`, [
      data("payload", "sku,stock\nVLV-10,14\nGSK-04,0\nPMP-88,6", "application/csv"),
    ], [], "stock.lina"),
    expected: [{ sku: "VLV-10", available: 14 }, { sku: "PMP-88", available: 6 }],
  },
  parcel,
  {
    id: "greeting", title: "Greet a visitor", category: "Messages",
    intro: "An address form sends a name, a language preference and a request ID. Build a small response for the caller.",
    why: "Use attributes for request metadata and vars for reusable settings. The ?? operator picks a greeting when a language has no entry in the dictionary.",
    try: "Change language in Attributes to fr, then to el. Only one of those keys exists in Variables.",
    project: workspace(`output application/json
var greetings = vars.greetings
var hello = greetings[attributes.language] ?? "Hi"
---
{
  requestId: attributes.id,
  message: \`\${hello}, \${payload.name}!\`
}`, [
      data("payload", { name: "Mika" }), data("vars", { greetings: { en: "Hello", fr: "Bonjour", de: "Hallo" } }),
      data("attributes", { id: "RQ-81", language: "de" }),
    ], [], "greeting.lina"),
    expected: { requestId: "RQ-81", message: "Hallo, Mika!" },
  },
  {
    id: "weather", title: "Decode a weather station", category: "Formats",
    intro: "A sensor writes one JSON reading per line. Report the warmest temperature and the average for the morning.",
    why: "The NDJSON reader collects the records. The selector .celsius extracts a column that both aggregations can use.",
    try: "Add a fourth line with a reading of 15. The average should be 12.",
    project: workspace(`output application/json
var readings = payload.celsius
---
{
  peak: max(readings),
  average: avg(readings)
}`, [data("payload", '{"hour":6,"celsius":8}\n{"hour":7,"celsius":11}\n{"hour":8,"celsius":14}', "application/x-ndjson")], [], "weather.lina"),
    expected: {peak:14, average:11},
  },
  {
    id: "receipts", title: "Trace a running total", category: "Language",
    intro: "Finance wants to see when the running balance changes. Follow the total after each payment.",
    why: "reduce passes the next number and the previous total to the function. log records the intermediate result in the console and returns that same value to the next step.",
    try: "Set the starting amount to 10. The first log entry will show 12.5.",
    project: workspace(`output application/json
---
payload reduce ((sale, total = 0) ->
  log("total", total + sale)
)`, [data("payload", [2.5, 6, 1.5, 10])], [], "payments.lina"),
    expected: 20,
  },
];
