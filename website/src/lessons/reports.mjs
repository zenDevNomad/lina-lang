import { check } from "./cases.mjs";

const parcels = [{city:"Oslo",kg:2},{city:"Lima",kg:4},{city:"Oslo",kg:3}];
const extra = [{city:"Linz",kg:1},{city:"Bern",kg:3}];

export default {
  title: "The dispatch desk", icon: "chart-bar",
  lessons: [
    {
      id: "reduce", title: "Balance the load", guide: "guide/variables-and-functions",
      intro: "There’s one number the crew needs before takeoff. How many kilos are aboard?",
      concept: "`reduce` carries a value from one item to the next. In `(p, total = 0)`, the first argument is a parcel. The second holds the running total and starts at zero.",
      task: "The starter counts parcels. Accumulate their weights instead. An empty flight should weigh zero.",
      hint: "Replace the constant one with `p.kg`. The result of each addition becomes the next total.",
      starter: "payload reduce (p, total = 0) ->\n  total + 1",
      solution: "payload reduce (p, total = 0) ->\n  total + p.kg",
      why: "The total moved through 0, 2, 6 and 9. For a plain sum, `sum(payload.kg)` is shorter. Reduce also works when each step needs a custom rule.",
      cases: [check(9,parcels),check(4,extra),check(0,[])],
    },
    {
      id: "group", title: "A pile for each city", guide: "guide/variables-and-functions",
      intro: "There are two parcels for Oslo. The ground crew wants one pile per destination, with each parcel’s details intact.",
      concept: "`groupBy` turns an array into an object. Each distinct string key returned by the function becomes a field. Its value is an array of all the original items with that key.",
      task: "Group the parcels by city. At present the script makes a pile for each weight.",
      hint: "Change the key expression after `groupBy` to `$.city`. A city is already a string.",
      starter: "payload groupBy ($.kg as String)",
      solution: "payload groupBy $.city",
      why: "The Oslo field holds both parcels, in order. Even the single Lima parcel lives inside an array.",
      cases: [check({Oslo:[parcels[0],parcels[2]],Lima:[parcels[1]]},parcels),check({Linz:[extra[0]],Bern:[extra[1]]},extra)],
    },
    {
      id: "map-object", title: "Weigh each pile", guide: "guide/objects-and-arrays",
      intro: "The crew has grouped the mail by city. The loading sheet needs the same city names, each paired with a total weight.",
      concept: "`mapObject` receives a field’s value and key. Its function returns an object. The parentheses in `(city)` use the value of the variable as a field name.",
      task: "Replace each parcel count with the sum of the weights for that city.",
      hint: "Inside the function, `bag` is an array. Project its `kg` column and pass it to `sum`.",
      starter: "var piles = payload groupBy $.city\n---\npiles mapObject (bag, city) -> {\n  (city): sizeOf(bag)\n}",
      solution: "var piles = payload groupBy $.city\n---\npiles mapObject (bag, city) -> {\n  (city): sum(bag.kg)\n}",
      why: "Grouping gave you one array per destination. Mapping the fields let you calculate a separate sum for each array.",
      cases: [check({Oslo:5,Lima:4},parcels),check({Linz:1,Bern:3},extra)],
    },
    {
      id: "pluck", title: "Turn keys into rows", guide: "reference/stdlib/lina-core/#pluck",
      intro: "A spreadsheet wants one row per city. The city names currently live in field names, so there’s no city column to export.",
      concept: "`pluck` visits object fields in order. Like `mapObject` it gets the value first and the key second. It collects each returned value in an array.",
      task: "Add the key to each row as a field named city. Keep the weight in kg.",
      hint: "The parameter `name` already holds the key. Use it as the value in `city: name`.",
      starter: "payload pluck (weight, name) -> {\n  kg: weight\n}",
      solution: "payload pluck (weight, name) -> {\n  city: name,\n  kg: weight\n}",
      why: "Turning keys into ordinary data is a useful step before CSV export. Every row now has the same two fields.",
      cases: [check([{city:"Oslo",kg:5},{city:"Lima",kg:4}],{Oslo:5,Lima:4}),check([{city:"Bern",kg:3}],{Bern:3})],
    },
    {
      id: "join", title: "Look up a destination", guide: "cookbook/join-two-inputs",
      intro: "Your manifest contains airport codes. Another input, airports, contains the corresponding city names. One airport has yet to join the directory.",
      concept: "`indexBy` builds a lookup object from an array. Its function chooses the key for each record. `directory[code]` uses a variable as a key and returns null for an unknown code.",
      task: 'Replace the raw codes with city names. Print `"Unknown"` for any missing airport.',
      hint: "Look up `directory[code].city` after the arrow, then give it a default with `??`.",
      starter: 'var directory = indexBy(airports, (a) -> a.id)\n---\npayload map (code) -> code',
      solution: 'var directory = indexBy(airports, (a) -> a.id)\n---\npayload map (code) ->\n  directory[code].city ?? "Unknown"',
      why: "A lookup object lets each parcel find its destination directly. You used the default only when that lookup came up empty.",
      cases: [
        check(["Lima","Unknown","Oslo"],["LIM","KIX","OSL"],{airports:[{id:"OSL",city:"Oslo"},{id:"LIM",city:"Lima"}]}),
        check(["Osaka","Osaka"],["KIX","KIX"],{airports:[{id:"KIX",city:"Osaka"}]}),
      ],
    },
    {
      id: "pipeline", title: "The last two spaces", guide: "guide/objects-and-arrays",
      intro: "The rack has room for two more parcels. Among those cleared to travel, take the two lightest.",
      concept: "The output of each operation becomes the input to the next one. Use the header to name intermediate results. You can temporarily return any name below `---` to inspect it.",
      task: "The starter filters and sorts correctly. After sorting, return just the first two tracking numbers in order.",
      hint: "Apply the inclusive range `[0 to 1]` to the sorted array before selecting `.id`.",
      starter: "var ready = payload filter $.cleared\nvar lightest = ready orderBy $.kg\n---\nlightest.id",
      solution: "var ready = payload filter $.cleared\nvar lightest = ready orderBy $.kg\n---\nlightest[0 to 1].id",
      why: "Filtering first kept the uncleared parcel out. Sorting before slicing ensured the two selected parcels were the lightest eligible ones.",
      cases: [
        check(["C","B"],[{id:"A",kg:4,cleared:true},{id:"B",kg:2,cleared:true},{id:"C",kg:1,cleared:true},{id:"D",kg:.5,cleared:false}]),
        check(["T","J"],[{id:"J",kg:5,cleared:true},{id:"T",kg:2,cleared:true},{id:"X",kg:1,cleared:false}]),
      ],
    },
  ],
};
