import { check } from "./cases.mjs";

const parse = 'import Runtime from "lina::Runtime"\nvar weight = (text) ->\n  Runtime.orElse(\n    Runtime.try(() -> text as Number),\n    () -> ';

export default {
  title: "Tools you can reuse", icon: "function",
  lessons: [
    {
      id: "functions", title: "Set a default rate", guide: "guide/variables-and-functions",
      intro: "Most routes charge two coins per kilo. The island route charges three. One function can price both.",
      concept: "A function is a value you can name with `var`. The type after a parameter describes its input. The type before the arrow describes the return value. A default fills in a missing argument.",
      task: "Keep the standard quote. In the island call, pass 3 as the second argument to override the default rate.",
      hint: "Separate arguments with a comma. The island call should pass `payload.kg` followed by `3`.",
      starter: "var price = (kg: Number, rate = 2): Number ->\n  kg * rate\n---\n{\n  standard: price(payload.kg),\n  island: price(payload.kg)\n}",
      solution: "var price = (kg: Number, rate = 2): Number ->\n  kg * rate\n---\n{\n  standard: price(payload.kg),\n  island: price(payload.kg, 3)\n}",
      why: "Both calls used the same formula. Supplying the second argument affected only the island quote.",
      cases: [check({standard:8,island:12},{kg:4}),check({standard:1,island:1.5},{kg:.5})],
    },
    {
      id: "types", title: "Check a parcel’s shape", guide: "guide/types-and-schemas",
      intro: "One supplier puts weights in quotes. The loading calculation accepts only numbers. Separate the well-formed parcels before doing arithmetic.",
      concept: "A `type` alias names a shape. The test `value is Parcel` returns a Boolean. It checks the current type without converting the value.",
      task: "Tighten the Parcel type so kg must be a Number. Keep the existing id requirement.",
      hint: "Replace `Any` with `Number`. The string `\"4\"` should fail the test.",
      starter: "type Parcel = { id: String, kg: Any }\n---\npayload map (p) -> p is Parcel",
      solution: "type Parcel = { id: String, kg: Number }\n---\npayload map (p) -> p is Parcel",
      why: "An is test lets you decide what to do with an invalid item. A conversion with `as` would ask Lina to change the value.",
      cases: [
        check([true,false,false],[{id:"A",kg:4},{id:"B",kg:"4"},{kg:1}]),
        check([false,true],[{id:7,kg:2},{id:"T",kg:0}]),
      ],
    },
    {
      id: "generics", title: "Keep the item type", guide: "guide/types-and-schemas",
      intro: "The desk picks the next city from a list of names and the next gate from a list of numbers. Both operations follow the same rule.",
      concept: "A type parameter like `T` stands for a type chosen at each call. In `Array<T>` it names the item type. Reusing `T` ties the fallback and the return value to that same type.",
      task: "Return the first entry if present and the fallback if the list is empty. The starter always chooses the fallback.",
      hint: "Put `items[0] ??` before `fallback` in the function body. An out-of-range index yields null.",
      starter: 'var firstOr = <T>(items: Array<T>, fallback: T): T ->\n  fallback\n---\n{\n  city: firstOr(payload.cities, "Home"),\n  gate: firstOr(payload.gates, 1)\n}',
      solution: 'var firstOr = <T>(items: Array<T>, fallback: T): T ->\n  items[0] ?? fallback\n---\n{\n  city: firstOr(payload.cities, "Home"),\n  gate: firstOr(payload.gates, 1)\n}',
      why: "The first call used strings. The second used numbers. Both calls express the same relationship between an item and its fallback.",
      cases: [
        check({city:"Bern",gate:1},{cities:["Bern","Lima"],gates:[]}),
        check({city:"Home",gate:8},{cities:[],gates:[8,3]}),
      ],
    },
    {
      id: "patterns", title: "Sort tracking numbers", guide: "guide/strings",
      intro: "An old scanner accepts a label only when it has two capital letters, a hyphen and exactly three digits.",
      concept: "A regular expression lives between slashes. The class `[A-Z]` matches one capital letter. A count in braces repeats the preceding part. `matches` tests the entire string.",
      task: "The pattern already checks the letters. Change its digit count from two to three.",
      hint: "Change only the last `{2}` to `{3}`. Keep the hyphen and both slashes.",
      starter: "var tracking = /[A-Z]{2}-[0-9]{2}/\n---\npayload filter (id) -> id matches tracking",
      solution: "var tracking = /[A-Z]{2}-[0-9]{3}/\n---\npayload filter (id) -> id matches tracking",
      why: "A precise count rules out short and long codes. A lowercase prefix still fails because the letter range is uppercase.",
      cases: [
        check(["LN-204"],["LN-204","LN-20","ln-300","LN-4001"]),
        check(["AA-000","KR-741"],["AAA-101","AA-000","KR-741"]),
      ],
    },
    {
      id: "dates", title: "Cross a leap day", guide: "guide/numbers-dates-periods",
      intro: "The courier promises delivery two days after dispatch. February is almost over, and this year has an extra day.",
      concept: "An import gives a module a local name. `Periods.days(n)` builds a period. Convert the shipping string to a Date before adding the period so the calendar handles month boundaries.",
      task: "Add two days to the dispatch date. The result should land on March 1.",
      hint: "Change the argument to `Periods.days`. The same calculation also needs to work at the end of December.",
      starter: 'import Periods from "lina::core::Periods"\nvar start = payload.sent as Date\n---\nstart + Periods.days(1)',
      solution: 'import Periods from "lina::core::Periods"\nvar start = payload.sent as Date\n---\nstart + Periods.days(2)',
      why: "The first delivery crosses February 29 and the second crosses into a new year. You didn’t need to count the days in either month.",
      cases: [check("2024-03-01",{sent:"2024-02-28"}),check("2027-01-01",{sent:"2026-12-30"})],
    },
    {
      id: "recovery", title: "Keep a faulty reading visible", guide: "guide/errors-and-debugging",
      intro: "A faulty scale sends the text n/a. Reporting a weight of zero would make a failed measurement look like a real reading.",
      concept: "`Runtime.try` takes a function with no arguments so it can run the conversion and catch a failure. `Runtime.orElse` takes another function to supply a value only on failure.",
      task: "Return null for an unreadable weight. Keep valid numbers, including an actual zero.",
      hint: "Change the fallback function `() -> 0` to return `null`. A plain `??` cannot recover from a failed conversion.",
      starter: parse+"0\n  )\n---\npayload map weight($)",
      solution: parse+"null\n  )\n---\npayload map weight($)",
      why: "Only the conversion is inside the recovery step. Bad readings are visible and the rest of the batch can still travel.",
      cases: [check([4,null,0],["4","n/a","0"]),check([null,2.5],["?","2.5"])],
    },
  ],
};
