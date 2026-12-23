import { check } from "./cases.mjs";

const parcels = [{city:"Lima",kg:4},{city:"Oslo",kg:1},{city:"Kyoto",kg:2}];
const night = [{city:"Bern",kg:5},{city:"Bern",kg:3}];

export default {
  title: "Filter and sort", icon: "tray",
  lessons: [
    {
      id: "projection", title: "Read a column", guide: "guide/selectors",
      intro: "The manifest is an array of parcel objects. The pilot only needs the itinerary.",
      concept: "A field selector on one object picks one value. On an array, it collects that field from the objects that have it. This is called a projection.",
      task: "Return an array of cities in the original order. Keep repeated stops.",
      hint: "Look at the difference between `payload[0].city` and `payload.city`. Remove the single index.",
      starter: "payload[0].city",
      solution: "payload.city",
      why: "The dot projected a whole column with one selection. Two parcels headed to Bern still make two entries.",
      cases: [check(["Lima","Oslo","Kyoto"],parcels),check(["Bern","Bern"],night)],
    },
    {
      id: "map", title: "Print one label each", guide: "guide/variables-and-functions",
      intro: "The label maker accepts capital letters. A projection gives you the cities, but it can’t change their case.",
      concept: "`map` visits each item. The function `(p) -> p.city` names the current item `p` and returns its city. Every returned value gets a place in a new array.",
      task: "Wrap the city selection in `upper` to print one uppercase label per parcel.",
      hint: "Change only the expression to the right of the arrow. The argument to `upper` should be `p.city`.",
      starter: "payload map (p) -> p.city",
      solution: "payload map (p) -> upper(p.city)",
      why: "The function received one parcel at a time. The length and order stayed the same even where two labels matched.",
      cases: [check(["LIMA","OSLO","KYOTO"],parcels),check(["BERN","BERN"],night)],
    },
    {
      id: "filter", title: "Reserve the small bags", guide: "guide/objects-and-arrays",
      intro: "There’s a two-kilo limit on the rack. Heavier parcels travel below the cabin.",
      concept: "`filter` calls a function that returns true or false. It keeps the original items that passed the test. A projection with no matches yields `null`, so `?? []` gives the board an empty array.",
      task: "Show cities for parcels of at most two kilos. A flight with no small parcels should return an empty array.",
      hint: "Check `p.kg <= 2` inside the parentheses, before you select the city names.",
      starter: "(payload filter (p) -> p.kg > 2).city ?? []",
      solution: "(payload filter (p) -> p.kg <= 2).city ?? []",
      why: "Oslo and Kyoto fit on the rack. The night flight has no matches, so its result is an array with zero items.",
      cases: [check(["Oslo","Kyoto"],parcels),check([],night)],
    },
    {
      id: "shorthand", title: "Number the stops", guide: "guide/variables-and-functions",
      intro: "The pilot numbers stops from one. The computer numbers positions from zero. Let’s translate between the two.",
      concept: "In a short `map` expression, `$` is the item and `$$` is its index. Inside a quoted string, `$(…)` inserts the value of an expression into the text.",
      task: "Add one to each index inside the first interpolation. Keep the city after the dot.",
      hint: "Change `$($$)` to `$($$ + 1)`. The equivalent named function starts with `(p, i) ->`.",
      starter: 'payload map "$($$). $($.city)"',
      solution: 'payload map "$($$ + 1). $($.city)"',
      why: "The first dollar opens an interpolation. Inside it, the two dollars refer to the index. A repeated city still gets a fresh number.",
      cases: [check(["1. Lima","2. Oslo","3. Kyoto"],parcels),check(["1. Bern","2. Bern"],night)],
    },
    {
      id: "ordering", title: "Plan one stop per city", guide: "guide/objects-and-arrays",
      intro: "The route board needs a single entry for each city, in alphabetical order. Two deliveries to the same city share a stop.",
      concept: "`orderBy` sorts by the value you return. `distinctBy` keeps the first item for each distinct key. The key can be a selected field like `$.city` or the whole item `$`.",
      task: "Keep the alphabetical ordering, then drop repeated city names from the projected array.",
      hint: "The starter already returns an array of strings. Append `distinctBy $` to compare each entire string.",
      starter: "(payload orderBy $.city).city",
      solution: "(payload orderBy $.city).city distinctBy $",
      why: "You kept the original parcels intact and removed repetition only in the list used for the board.",
      cases: [
        check(["Kyoto","Lima","Oslo"],[...parcels,parcels[0]]),
        check(["Bern"],night),
      ],
    },
    {
      id: "flat-map", title: "Unpack the sacks", guide: "reference/stdlib/lina-core/#flatmap",
      intro: "Each sack contains an array of tracking numbers. The scanner accepts one long list, even when some sacks are empty.",
      concept: "`map` returns an array for each sack here. `flatMap` expects an array from each call and concatenates those results into one array. It removes one level of nesting.",
      task: "Replace the operation that builds an array of arrays. Return the tracking numbers in sack order.",
      hint: "Use `flatMap` with the same function. The capital M is significant.",
      starter: "payload map (sack) -> sack.ids",
      solution: "payload flatMap (sack) -> sack.ids",
      why: "The empty sack contributes zero tracking numbers. None of the other numbers change position relative to each other.",
      cases: [
        check(["A","B","C"],[{ids:["A","B"]},{ids:[]},{ids:["C"]}]),
        check([7,9],[{ids:[7]},{ids:[9]}]),
      ],
    },
  ],
};
