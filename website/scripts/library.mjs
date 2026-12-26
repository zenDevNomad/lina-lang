// The teaching notes of the Studio examples. Their scripts and inputs are in library.md.
import { readFileSync } from "node:fs";
import { examplesOfFile, projectFor } from "./examples-lib.mjs";
import { data, workspace } from "../src/lib/workspace.mjs";
import { featured } from "../src/lib/samples.mjs";
import { lessons } from "../src/lessons/index.mjs";
import { projectFor as lessonProject } from "../src/lessons/cases.mjs";

const recipes = [
  ["Formats","properties","Unpack a properties file",
    "Build a connection string from dotted keys and read a feature flag.",
    "Quotes keep the dots inside each key. The backslash joins two lines, and the Boolean conversion gives callers a flag they can test.",
    "Change feature.beta to false and add a word to the greeting’s second line."],
  ["Formats","lina-literals","Keep a date as a date",
    "Use a Lina literal to move a typed value between scripts.",
    "The vertical bars mark a date. The reader keeps its type, so the script can select the day without parsing a string.",
    "Try a leap day, then change the selector to month."],
  ["Formats","binary","Inspect a few bytes",
    "Compare the Base64 and hexadecimal representations of the same four bytes.",
    "The octet-stream reader treats the UTF-8 bytes as binary data. The encoders represent those bytes with two different alphabets.",
    "Add a single letter to the input. Look for padding at the end of the Base64 value."],
  ["Collections","group-and-aggregate","Compare sales regions",
    "Turn individual receipts into a report with one row per region.",
    "groupBy builds a keyed object. pluck visits each group and emits a row. A single pass through the groups gives you counts, averages and the biggest sale.",
    "Replace avg with min and give the field a name that matches its new meaning."],
  ["Collections","join-two-inputs","Look up customers",
    "Attach a customer’s name and country to each invoice using two separate inputs.",
    "indexBy builds the directory once. Brackets look up each ID while ?? supplies a missing name. Look for an unmatched invoice in the result.",
    "Add the missing customer to the customers input. Watch the placeholder disappear."],
  ["Collections","deduplicate","Clean a mailing list",
    "Keep the first signup for each email address, even when the capitalization differs.",
    "distinctBy compares the keys returned by the function. lower makes addresses comparable while preserving the original spelling in the result.",
    "Remove lower and see which addresses reappear."],
  ["Collections","flatten-nested-arrays","Pack one row per item",
    "Turn nested order lines into a picking list without losing the parent order number.",
    "The inner map can still read the outer order. flatMap removes the extra array around each group of lines.",
    "Replace flatMap with map to see the nested arrays before flattening."],
  ["Collections","pivot","Pivot a sales report",
    "Give every product its own column in a monthly CSV report.",
    "Collect distinct product names first. Each group can now produce all the columns, even for products that did not sell that month.",
    "Add a new product to a single month and inspect the other rows."],
  ["Messages","merge-objects-deeply","Apply nested settings",
    "Merge an environment’s overrides into a set of default settings.",
    "deepMerge descends into shared object fields. A change to one retry setting leaves its siblings intact.",
    "Change just one field inside retry in the overrides input. Compare it with the original payload."],
  ["Messages","null-handling","Omit optional fields",
    "Skip entire fields when there is no gift note or express upgrade.",
    "A condition after a parenthesized field controls its presence. A missing key and a key containing null can mean different things to an API.",
    "Set priority to high in the payload. Check whether express appears."],
  ["Messages","objects-and-arrays","Move a customer",
    "Edit a nested address while keeping the original object available.",
    "with creates a new value at the requested paths. The two output fields are independent copies, both derived from the same payload.",
    "Change York to Lisbon. Check whether the second copy moved too."],
  ["Messages","filter-by-date-range","Find tickets in a quarter",
    "Keep only the support tickets opened between two dates, including both endpoints.",
    "The script converts timestamps into dates before comparison. This keeps late-night tickets on the last day in the report.",
    "Move endDay to February 28 and compare the IDs."],
  ["Messages","metadata","Carry extra context",
    "Attach a currency and a source system to a price without changing the amount.",
    "The <~ operator attaches metadata. The metadata selector reads it back so you can explicitly include it in the serialized output.",
    "Change EUR to JPY and check that the amount is unchanged."],
  ["Formats","xml-namespaces-and-attributes","Unpack an XML invoice",
    "Read invoice attributes and repeated line items from a namespaced XML document.",
    "ns gives the namespace URI a short local name. The star selects every matching line. The @ selector reads an attribute.",
    "Copy a line, change its quantity and check the new array entry."],
  ["Formats","yaml","Inherit YAML defaults",
    "Pick the nightly job from a configuration file that uses YAML anchors.",
    "The reader resolves the alias and merges the defaults before the script selects nightly. Explicit settings on the job take precedence.",
    "Change a shared value in defaults. Check whether the nightly job overrides it."],
  ["Formats","url-encoded","Read a search form",
    "Turn a query string into typed search options and keep every selected color.",
    "Plus signs become spaces. Repeated keys survive as separate entries, so the multi-value selector collects them into an array.",
    "Append &color=teal to the input. All three colors should appear in order."],
  ["Formats","multipart","Unwrap a form upload",
    "Read a JSON order and a delivery note from one multipart message.",
    "The boundary separates parts. Each part’s Content-Type determines how Lina reads its content. The script can select fields from the JSON part directly.",
    "Change the note between the boundaries, keeping the blank line above it."],
  ["Formats","excel","Make a workbook",
    "Write typed rows to an Excel sheet in memory and read them back as JSON.",
    "Each top-level key names a sheet. The write and read calls let you examine how an Excel cell changes the representation of a date or number.",
    "Change one quantity and find the corresponding cell in the output."],
  ["Formats","flat-files","Decode fixed-width orders",
    "Read legacy records whose columns are defined by positions.",
    "Open orders.ffd in Files. The schema gives each run of characters a name, width and type so the reader knows where the fields end.",
    "Change the first five digits without changing the line length."],
  ["Formats","avro","Round-trip an Avro order",
    "Encode orders using a record schema and recover their values.",
    "The schema in Files gives the writer the field definitions it needs. Decoding the bytes shows which types survive a round trip.",
    "Change a status to a value outside the schema’s allowed set and inspect the diagnostic."],
  ["Formats","parse-text-lines","Parse a text log",
    "Split each log line into a date, time, severity and message.",
    "A regular expression captures the parts of each line separately. match distinguishes a recognized line from one that needs special handling.",
    "Append a line without a timestamp and see how the script handles it."],
  ["Language","conditionals-and-matching","Match mixed values",
    "Give numbers, strings and empty values different labels.",
    "Patterns run in order. A literal case can handle zero before a typed case accepts the rest of the numbers.",
    "Change the zero label, then add a second zero to the input."],
  ["Language","errors-and-debugging","Recover from a bad price",
    "Convert prices to numbers without losing the rest of the batch to one typo.",
    "Runtime.try receives a zero-argument function so it can observe a failed conversion. Runtime.orElse chooses the replacement only when that conversion fails.",
    "Use a different fallback to distinguish a failed conversion from a real zero."],
  ["Language","numbers-dates-periods","Calculate due dates",
    "Add calendar months and days to dates near the ends of months.",
    "Calendar arithmetic knows how long each month is. A period of one month can produce a different result from thirty days.",
    "Move the first date from 2024 to 2025 and check the February result."],
  ["Language","types-and-schemas","Reuse a typed function",
    "Get the first item of a page or a fallback of the same type.",
    "The type parameter T connects the array item, the fallback and the return value. Each call chooses its own T.",
    "Remove the items in one page and check which fallback is returned."],
  ["Language","validate-against-a-schema","Check an order contract",
    "Validate an incoming order against a JSON Schema before using it.",
    "The input declaration connects the payload to the schema in Files. Validation happens before the body runs.",
    "Remove orderId from the input. Read the error, then undo your edit."],
];

export function library() {
  const examples = examplesOfFile("scripts/library.md");
  const chapters = recipes.map(([category,id,title,intro,why,challenge]) => {
    const project = examples.has(id) && projectFor(examples.get(id));
    if (!project) throw new Error(`Cannot open ${id} in the browser`);
    return { id, title, category, intro, why, try: challenge, project };
  });
  // Use the same compiled message description as the CLI's round-trip tests.
  const descriptor = readFileSync("../tests/formats/protobuf/write-read-round-trip/resources/shop.desc");
  const protobuf = {
    id:"protobuf", title:"Pack a Protobuf order", category:"Formats",
    intro:"Send a customer and an order number through a binary message and read them back.",
    why:"The project file shop.desc describes the fields of shop.Order. Both calls use that description. The intermediate bytes can travel without field names.",
    try:"Change the last line to bytes and download the message. Switch back to the original script to decode it.",
    project:workspace(`output application/json
var props = {
  descriptorUrl: "classpath://shop.desc",
  messageType: "shop.Order"
}
var bytes = write(payload, "application/protobuf", props)
---
read(bytes, "application/protobuf", props)`,
      [data("payload",{id:12,customer:"Zoe",status:"NEW"})],
      [{name:"shop.desc",binary:true,text:descriptor.toString("base64")}],"order.lina"),
    expected: {id:12,customer:"Zoe",status:"NEW"},
  };
  // Reuse the checked solutions and their inputs when learners open Studio directly.
  const orders = [
    ["map", "Change the first product code. Its material number changes in the result."],
    ["join", "Add the missing account to the accounts input and give it a customer number. Check the second row."],
    ["typed-csv", "Change customer to Number in the Account type. What happens to the leading zeros?"],
    ["write-csv", "Enter a refund of 500 cents as a negative amount. Check the sign in the CSV."],
    ["xml-selectors", "Remove the asterisk before item. How many lines do you get back?"],
    ["modules", "Open lib/pricing.lina and change the discount factor to 0.9. Compare the totals."],
    ["won-products", "Set IsWon to true on the gasket row. Where does its code appear?"],
    ["reconcile", "Change the pump’s net amount to 46. The order now exceeds the quote by one euro."],
  ].map(([id, challenge]) => {
    const lesson = lessons.find(item => item.id === id);
    if (!lesson) throw new Error(`Missing tutorial example: ${id}`);
    const plain = text => text.replaceAll("`", "");
    return {
      id, title:lesson.title, category:"Orders", intro:plain(lesson.intro), why:plain(lesson.why), try:challenge,
      project:lessonProject(lesson, lesson.solution), expected:lesson.cases[0].expected,
    };
  });
  return [...featured, ...orders, ...chapters, protobuf];
}
