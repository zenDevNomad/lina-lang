// Featured examples are shared by the home page, the playground and the command-line downloads.
import { data, workspace } from "./workspace.mjs";

const manifest = data("payload", `[
  { "city": "oslo", "grams": 750 },
  { "city": "kyoto", "grams": 2000 }
]`);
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
  id: "parcel", title: "Convert a scale reading", category: "Start here", topic: "formats/csv",
  intro: "The scale sends grams. The carrier needs kilograms and the original parcel ID.",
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
  parcel,
  {
    id: "manifest", title: "Prepare a daily manifest", category: "Start here", topic: "cookbook/join-two-inputs",
    intro: "The scale records the weights. A second file lists the destination for each parcel ID. The carrier wants both in one XML document.",
    why: "routes[p.id] looks up the destination. The ! requires a match. Each row becomes a parcel element in the shipping namespace.",
    try: "Remove the entry for 008 from routes. What happens when the warehouse has a weight but no destination?",
    project: workspace(`ns ship urn:example:shipping
type Parcel = { id: String, grams: Number }
input payload: Array<Parcel>
output application/xml writeDeclaration=false
---
{
  ship#manifest: {
    (payload map (p) -> {
      ship#parcel @(id: p.id): {
        ship#destination: routes[p.id]!,
        ship#weightKg: p.grams / 1000
      }
    })
  }
}`, [
      data("payload", "id,grams\n007,750\n008,2000", "application/csv"),
      data("routes", { "007": "Oslo", "008": "Kyoto" }),
    ], [], "manifest.lina"),
    expected: `<ship:manifest xmlns:ship="urn:example:shipping">
  <ship:parcel id="007">
    <ship:destination>Oslo</ship:destination>
    <ship:weightKg>0.75</ship:weightKg>
  </ship:parcel>
  <ship:parcel id="008">
    <ship:destination>Kyoto</ship:destination>
    <ship:weightKg>2</ship:weightKg>
  </ship:parcel>
</ship:manifest>`,
  },
  {
    id: "warehouse", title: "Order to warehouse CSV", category: "Start here", topic: "formats/csv",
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
    id: "erp", title: "Order to ERP XML", category: "Start here", topic: "formats/xml",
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
    id: "stock", title: "Stock CSV to web shop JSON", category: "Start here", topic: "guide/script-structure",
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
  {
    id: "flight", title: "Price a mail flight", category: "Start here", topic: "guide/variables-and-functions",
    intro: "The payload lists parcels. Open Variables for the price per kilo and Attributes for the flight number.",
    why: "The selector parcels.kg collects the weights into an array. sum turns that array into a single number. The same weight sets both the total and the postage.",
    try: "Change rate in Variables to 4. The postage rises from 38.5 to 44. Then change the flight number in Attributes.",
    project: workspace(`output application/json
var parcels = payload.parcels
var weight = sum(parcels.kg)
---
{
  flight: attributes.flight,
  route: parcels map (p) -> upper(p.city),
  kg: weight,
  postage: weight * vars.rate
}`, [
      data("payload", `{
  "parcels": [
    { "city": "oslo", "kg": 2 },
    { "city": "lima", "kg": 4 },
    { "city": "kyoto", "kg": 5 }
  ]
}`), data("vars", { rate: 3.5 }), data("attributes", { flight: "LN-204" }),
    ], [], "postage.lina"),
    expected: {flight: "LN-204", route: ["OSLO", "LIMA", "KYOTO"], kg: 11, postage: 38.5},
  },
  {
    id: "mail", title: "From parcels to CSV", category: "Start here", topic: "formats/csv",
    intro: "Two JSON objects become two rows, with weights converted from grams to kilograms.",
    why: "Each call to map returns one object. Its keys give the CSV writer the column names. upper standardizes city names and division converts the weights.",
    try: "Add a 125-gram parcel for Rome. The last row should read ROME,0.125.",
    project: workspace(`output application/csv
---
payload map (p) -> {
  city: upper(p.city),
  kg: p.grams / 1000
}`, [manifest], [], "mail.lina"),
    expected: "city,kg\nOSLO,0.75\nKYOTO,2\n",
  },
  {
    id: "dispatch", title: "Read a departure board", category: "Start here", topic: "guide/script-structure",
    intro: "A timetable comes in as CSV. Send only the departures with free seats to a booking app.",
    why: "CSV cells are strings unless you declare types. Convert each seat count to a number before comparing it with zero.",
    try: "Change Oslo’s seat count from 0 to 1. Oslo should appear between Lima and Kyoto.",
    project: workspace(`output application/json
---
(payload filter (row) ->
  (row.seats as Number) > 0
) map (row) -> row.city`, [
      data("payload", "city,seats\nLima,3\nOslo,0\nKyoto,2", "application/csv"),
    ], [], "departures.lina"),
    expected: ["Lima", "Kyoto"],
  },
  {
    id: "labels", title: "Print XML luggage tags", category: "Start here", topic: "formats/xml",
    intro: "A printer expects one XML tag for every stop. Put each city in an attribute and the weight in the text.",
    why: "Parentheses inside an object expand the array of one-field objects. The repeated tag keys become sibling XML elements under the same root.",
    try: "Replace p.city with upper(p.city). The city names should change to OSLO and KYOTO.",
    project: workspace(`output application/xml writeDeclaration=false
---
{ tags: {
  (payload map (p) -> {
    tag @(city: p.city): p.grams
  })
} }`, [manifest], [], "tags.lina"),
    expected: '<tags>\n  <tag city="oslo">750</tag>\n  <tag city="kyoto">2000</tag>\n</tags>',
  },
  {
    id: "stamp", title: "Greet a visitor", category: "Messages", topic: "guide/null-handling",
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
    id: "sorter", title: "Sort a bag of mail", category: "Collections", topic: "guide/conditionals-and-matching",
    intro: "Choose an envelope, a box or a freight label for each parcel. The scale reports grams.",
    why: "The first matching condition wins. Test the smallest weight first so light parcels do not all end up in boxes.",
    try: "The middle parcel is exactly on the boundary. Change <= to < and watch it move to freight.",
    project: workspace(`output application/json
var label = (g: Number) ->
  if (g <= 100) "letter"
  else if (g <= 2000) "box"
  else "freight"
---
payload map (grams) -> label(grams)`, [data("payload", [45, 2000, 4800])], [], "sort.lina"),
    expected: ["letter", "box", "freight"],
  },
  {
    id: "route", title: "Find the missing stop", category: "Messages", topic: "cookbook/join-two-inputs",
    intro: "The manifest stores only airport codes. Open the airports input to see the lookup table for your routing service.",
    why: "Each code selects a value by its key. A missing key yields null. A default keeps the route the same length and makes the gap visible.",
    try: "Add the entry OSL with the value Oslo to airports. The placeholder should disappear.",
    project: workspace(`output application/json
---
payload.stops map (code) -> {
  airport: code,
  city: airports[code] ?? "Unknown"
}`, [data("payload", {stops:["HND","OSL","LIM"]}), data("airports", {HND:"Tokyo", LIM:"Lima"})], [], "route.lina"),
    expected: [{airport:"HND",city:"Tokyo"},{airport:"OSL",city:"Unknown"},{airport:"LIM",city:"Lima"}],
  },
  {
    id: "weather", title: "Decode a weather station", category: "Formats", topic: "formats/ndjson",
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
    id: "prices", title: "Share a price rule", category: "Language", topic: "guide/modules",
    intro: "Ground staff and pilots use the same pricing formula. Give the rule its own file so both scripts can import it.",
    why: "The Files menu contains lib/rates.lina. Its exported function has typed parameters and a default rate. The main script supplies only a weight.",
    try: "Open the module and change the default rate to 6. The first price becomes 4.5.",
    project: workspace(`import rates from "./lib/rates.lina"
output application/json
---
payload map (p) -> {
  city: p.city,
  price: rates.fee(p.grams)
}`, [manifest], [{name:"lib/rates.lina",text:`export var fee = (
  grams: Number,
  rate: Number = 4
): Number -> grams / 1000 * rate`}], "fees.lina"),
    expected: [{city:"oslo",price:3},{city:"kyoto",price:8}],
  },
  {
    id: "receipts", title: "Trace a running total", category: "Language", topic: "guide/errors-and-debugging",
    intro: "A kiosk reports the day’s stamp sales. Follow the accumulator after each new visitor.",
    why: "reduce passes the next number and the previous total to the function. log records the intermediate result in the console and returns that same value to the next step.",
    try: "Set the starting amount to 10. The first log entry will show 12.5.",
    project: workspace(`output application/json
---
payload reduce ((sale, total = 0) ->
  log("total", total + sale)
)`, [data("payload", [2.5, 6, 1.5, 10])], [], "kiosk.lina"),
    expected: 20,
  },
];
