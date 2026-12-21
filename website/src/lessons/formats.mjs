import { check } from "./cases.mjs";
import { featured, parcel } from "../lib/samples.mjs";

const mail = featured.find(item => item.id === "mail");

export default {
  title: "Crossing formats", icon: "arrows-left-right",
  lessons: [
    {
      id: "read-csv", title: "Read a CSV scale", guide: "formats/csv",
      intro: "The warehouse scale exports a CSV file. Open the payload to see the column names on the first line and a reading on each later line.",
      concept: "The CSV reader makes an array of objects. Without a type declaration, even digits arrive as strings. The expression `text as Number` converts a numeric string for arithmetic.",
      task: "Return an array of weights as numbers. The JSON result should show digits without quotes.",
      hint: "Keep the map. Add `as Number` immediately after `row.grams`.",
      starter: "payload map (row) -> row.grams",
      solution: "payload map (row) -> row.grams as Number",
      why: "CSV has no built-in numeric type. Converting at the boundary gives later calculations actual numbers to work with.",
      cases: [
        check([750,2000],"city,grams\noslo,750\nkyoto,2000\n",{},"application/csv"),
        check([42.5],"city,grams\nbern,42.5\n",{},"application/csv"),
      ],
    },
    {
      id: "typed-csv", title: "Keep the parcel ID", guide: "guide/script-structure/#typed-text-inputs",
      intro: "The carrier rejects parcel 7. The label says 007. The scale sends the ID and the weight as CSV.",
      concept: "A declared input type tells the CSV reader how to read each column. A String keeps every digit. A Number lets you calculate the weight in kilograms.",
      task: "Change the type of id so the result keeps its leading zeros. Leave grams as a number.",
      hint: "In the Parcel type, change `id: Number` to `id: String`.",
      starter: parcel.project.script.replace("id: String", "id: Number"),
      solution: parcel.project.script,
      why: "You can declare these types in your mapping. If a partner provides a schema, you can also check an input against that contract.",
      cases: [
        check(parcel.expected, parcel.project.inputs[0].text, {}, "application/csv"),
        check([{parcelId: "008", weightKg: 2}], "id,grams\n008,2000", {}, "application/csv"),
      ],
    },
    {
      id: "write-csv", title: "Make the film’s manifest", guide: "formats/csv", mime: "application/csv",
      intro: "Here’s the scene from Special Delivery. Two parcels arrive as JSON. The dispatch desk needs a CSV file with uppercase cities and weights in kilograms.",
      concept: "The `output` line chooses a writer. With `application/csv`, each object becomes a row and its field names supply the column headings. The body still works with Lina values.",
      task: "Keep the column named kg and convert grams to kilos. There are 1,000 grams in one kilogram.",
      hint: "Divide `p.grams` by 1000. The output writer will print the numbers for you.",
      starter: mail.project.script.replace(" / 1000",""),
      solution: mail.project.script,
      why: "The calculation changes only the values. The writer takes care of commas, newlines and the header row.",
      cases: [
        check(mail.expected,mail.project.inputs[0].text),
        check("city,kg\nGRAZ,0.125\n",[{city:"graz",grams:125}]),
      ],
    },
    {
      id: "xml-selectors", title: "Read repeated XML tags", guide: "formats/xml",
      intro: "The old sorting machine sends XML. Its manifest has two parcel elements with the same name and a tracking number on each.",
      concept: "`.parcel` picks one element. `.*parcel` picks all siblings with that name. An attribute is a value inside a start tag, selected with `.@id`.",
      task: "Return the id attributes of every parcel under bag as an array of strings.",
      hint: "Look for the dot before `parcel`. Insert an asterisk between that dot and the word.",
      starter: "payload.bag.parcel.@id",
      solution: "payload.bag.*parcel.@id",
      why: "A multi-value selector collected the siblings. The attribute selector then ran across all the selected elements.",
      cases: [
        check(["P7","P9"],'<bag><parcel id="P7"/><parcel id="P9"/></bag>',{},"application/xml"),
        check(["P1"],'<bag><parcel id="P1"/></bag>',{},"application/xml"),
      ],
    },
    {
      id: "write-xml", title: "Write a luggage tag", guide: "formats/xml", mime: "application/xml",
      intro: "The printer wants one tag element. Its text is the city and its id attribute holds the tracking number.",
      concept: "An XML document needs one root element. In the output object, `tag @(id: value)` puts an attribute on that element. The value after the final colon supplies its content.",
      task: "Replace the placeholder id with the incoming tracking number. Leave the city as the text of the tag.",
      hint: "Put `payload.id` inside the attribute list. Remove the quotes around the placeholder.",
      starter: 'output application/xml writeDeclaration=false\n---\n{ tag @(id: "TBD"): payload.city }',
      solution: "output application/xml writeDeclaration=false\n---\n{ tag @(id: payload.id): payload.city }",
      why: "External data stayed in the object until the XML writer serialized it. The writer even escaped the ampersand in the second destination.",
      cases: [
        check('<tag id="P7">Oslo</tag>',{id:"P7",city:"Oslo"}),
        check('<tag id="P8">Bath &amp; Wells</tag>',{id:"P8",city:"Bath & Wells"}),
      ],
    },
    {
      id: "read", title: "Unwrap JSON inside JSON", guide: "reference/stdlib/lina-core/#read",
      intro: "Look closely at the backslashes in the payload. The sensor has placed a complete JSON document inside a string field.",
      concept: "`read(text, mime)` parses text using a named format. Its partner `write(value, mime)` produces encoded content. The MIME type tells Lina which format to use.",
      task: "The header has already parsed the inner document. Return only its temperature field, `celsius`.",
      hint: "Select `.celsius` on `reading`. Selecting it on `payload.detail` would search a string for an object field.",
      starter: 'var reading = read(payload.detail, "application/json")\n---\nreading',
      solution: 'var reading = read(payload.detail, "application/json")\n---\nreading.celsius',
      why: "The outer reader decoded the envelope. The explicit call to read decoded a second layer and gave you a number.",
      cases: [check(8,{detail:'{"celsius":8,"hour":7}'}),check(-3,{detail:'{"celsius":-3}'})],
    },
    {
      id: "ndjson", title: "Send one event per line", guide: "formats/ndjson", mime: "application/x-ndjson",
      intro: "The station sends a YAML list once an hour. A log viewer expects newline-delimited JSON, with a complete JSON object on each line.",
      concept: "The input tab’s format chooses the reader. A YAML list becomes an array. The NDJSON writer takes that array and emits one record per line, without surrounding brackets.",
      task: "Change only the output format. Send the two YAML records as NDJSON.",
      hint: "Set the output MIME type to `application/x-ndjson`. The body can remain `payload`.",
      starter: "output application/json\n---\npayload",
      solution: "output application/x-ndjson\n---\npayload",
      why: "The script’s body didn’t need to know about either file format. You changed how to represent the values, leaving the values alone.",
      cases: [
        check('{"city":"Oslo"}\n{"city":"Lima"}\n',"- city: Oslo\n- city: Lima\n",{},"application/yaml"),
        check('{"city":"Bern"}\n',"- city: Bern\n",{},"application/yaml"),
      ],
    },
  ],
};
