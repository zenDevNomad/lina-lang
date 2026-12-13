import { check } from "./cases.mjs";

const schema = {
  type: "object",
  required: ["id","kg"],
  properties: { id: { type:"string" }, kg: { type:"number" }, express: { type:"boolean" } },
};
const contract = 'schema Parcel from "./parcel.schema.json" format application/json\ninput payload schema Parcel\n---\n';
const fares = 'import rates from "./lib/rates.lina"\n---\n';
const tagged = "var weight = payload.kg <~ { scale: attributes.source }\n---\n";
const line = (city, kg, cleared) => ({city, kg, cleared});

export default {
  title: "Special delivery", icon: "package",
  lessons: [
    {
      id: "metadata", title: "Remember the scale", guide: "guide/metadata",
      intro: "Two scales can report the same number. When you need to trace a surprising reading, the source matters too.",
      concept: "`<~` attaches an object of metadata to a value. The value still behaves like a number. `.^` reads all its metadata and `.^key` reads one piece.",
      task: "Keep the numeric weight and replace the null placeholder with the scale name stored on the weight.",
      hint: "Read the key called `scale` with `weight.^scale`. Read it before doing any arithmetic on the weight.",
      starter: tagged+"{ kg: weight, from: null }",
      solution: tagged+"{ kg: weight, from: weight.^scale }",
      why: "An ordinary JSON number cannot carry this metadata. Selecting the scale into a normal field makes it visible to the next system.",
      cases: [
        check({kg:2,from:"North"},{kg:2},{attributes:{source:"North"}}),
        check({kg:2,from:"South"},{kg:2},{attributes:{source:"South"}}),
      ],
    },
    {
      id: "modules", title: "Share a price list", guide: "guide/modules",
      intro: "Two depots need exactly the same postage rules. Putting the rules in a separate file gives both depots a place to import them from.",
      concept: "Open `lib/rates.lina`. An `export` makes a name available outside that module. The main script imports the file as `rates` and uses a dot to select a function.",
      task: "Apply the express rate to each weight in the payload. The starter currently applies the standard rate.",
      hint: "Look at the exported names in the module. Replace `rates.standard` with `rates.express`.",
      files: [{name:"lib/rates.lina",text:"export var standard = (kg) -> kg * 2\nexport var express = (kg) -> standard(kg) + 3"}],
      starter: fares+"payload map (kg) -> rates.standard(kg)",
      solution: fares+"payload map (kg) -> rates.express(kg)",
      why: "The express function reuses the standard calculation and adds one fee. Both parts live together in the rates file.",
      cases: [check([5,9],[1,3]),check([4,13],[.5,5])],
    },
    {
      id: "schemas", title: "Agree on a contract", guide: "guide/types-and-schemas",
      intro: "A partner has sent a JSON Schema along with the mail. Open the schema file and compare the required list with the available properties.",
      concept: "A `schema` declaration loads the contract. The `input` line applies it to the incoming payload. An optional field can still be absent in a valid message.",
      task: "Return the id and a Boolean named rush. Use the optional express field when present and default to false when it’s missing.",
      hint: "Use `payload.express ?? false` for rush. In the playground, try removing a required field to see a validation error.",
      files: [{name:"parcel.schema.json",text:JSON.stringify(schema,null,2)}],
      starter: contract+"{ id: payload.id, rush: payload.express }",
      solution: contract+"{ id: payload.id, rush: payload.express ?? false }",
      why: "The schema enforces what the partner promised. Your script chooses what a missing optional field means for this particular label.",
      cases: [check({id:"P7",rush:false},{id:"P7",kg:4}),check({id:"P9",rush:true},{id:"P9",kg:2,express:true})],
    },
    {
      id: "debugging", title: "Follow a number", guide: "guide/errors-and-debugging",
      intro: "Someone has quoted postage in grams as if they were kilos. The total is a thousand times too high. Look at the log under the result.",
      concept: "`log(label, value)` records a value and returns it unchanged. You can place it around an intermediate calculation while keeping the result usable.",
      task: "Convert the total grams to kilos inside the logged expression. Charge two coins per kilo. Check that the log now reports kilos.",
      hint: "Divide the sum by 1000 inside the call to `log`. Leave the final multiplication alone.",
      starter: 'var kilos = log("kg", sum(payload.grams))\n---\nkilos * 2',
      solution: 'var kilos = log("kg", sum(payload.grams) / 1000)\n---\nkilos * 2',
      why: "The first log now shows 1.5, and twice that amount is 3. Logging at a unit boundary helps locate the first incorrect value.",
      cases: [check(3,[{grams:500},{grams:1000}]),check(1.5,[{grams:750}])],
    },
    {
      id: "departure-board", title: "Build a departure board", guide: "guide/objects-and-arrays",
      intro: "You’re on your own for the last two flights. The board needs a sorted list of destinations. Some parcels are still waiting for clearance.",
      concept: "Decide what each step should return before writing the next one. First keep eligible parcels, then collect names. Work on those names until they’re ready for the display.",
      task: "Show only cleared destinations. Convert names to uppercase, remove duplicates and sort alphabetically. Two spellings of Oslo should become one stop.",
      hint: "Start with `payload filter $.cleared`. Map with `upper($.city)` before applying `distinctBy $` and `orderBy $`.",
      starter: "payload.city",
      solution: "var ready = payload filter $.cleared\nvar names = ready map upper($.city)\n---\nnames distinctBy $ orderBy $",
      why: "Normalizing before removing duplicates let oslo and Oslo meet as OSLO. Starting with filter kept the waiting parcel off the board.",
      cases: [
        check(["BERN","OSLO"],[line("oslo",2,true),line("Lima",1,false),line("Bern",1,true),line("Oslo",3,true)]),
        check(["KOBE","LIMA"],[line("lima",3,true),line("Kobe",7,true),line("Tokyo",1,false)]),
        check([],[line("Rome",1,false)]),
      ],
    },
    {
      id: "manifest", title: "Clear Pip for takeoff", guide: "guide/script-structure",
      intro: "One last message, three inputs. The pilot needs a manifest that works for this flight and the next one, even if the plane leaves empty.",
      concept: "Inspect each tab and decide which input owns each fact. Name the cleared parcels so the number of items and the total weight refer to the same group.",
      task: "Return the flight number from Attributes, the count of cleared parcels, and their postage at the rate in Variables. An empty flight costs zero.",
      hint: "Use `filter` on `payload` and `sizeOf` for the count. Sum the cleared kg column with `sum(ready.kg ?? [])` and multiply by `vars.rate`.",
      starter: '{\n  flight: "",\n  count: sizeOf(payload),\n  postage: 0\n}',
      solution: "var ready = payload filter $.cleared\nvar kilos = sum(ready.kg ?? [])\n---\n{\n  flight: attributes.flight,\n  count: sizeOf(ready),\n  postage: kilos * vars.rate\n}",
      why: "You combined three inputs, selected the right records and handled the empty flight. Pip has a manifest for every trip. Take it to the playground and add your own route.",
      cases: [
        check({flight:"LN-204",count:2,postage:17.5},[line("Lima",2,true),line("Bern",7,false),line("Oslo",3,true)],{vars:{rate:3.5},attributes:{flight:"LN-204"}}),
        check({flight:"LN-311",count:1,postage:6},[line("Linz",4,true)],{vars:{rate:1.5},attributes:{flight:"LN-311"}}),
        check({flight:"LN-404",count:0,postage:0},[],{vars:{rate:2},attributes:{flight:"LN-404"}}),
      ],
    },
  ],
};
