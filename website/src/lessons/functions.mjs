import { check } from "./cases.mjs";

const parse = 'import Runtime from "lina::Runtime"\nvar quantity = (text) ->\n  Runtime.orElse(\n    Runtime.try(() -> text as Number),\n    () -> ';

export default {
  title: "Business rules", icon: "function",
  lessons: [
    {
      id: "functions", title: "Compare two prices",
      intro: "The list price is €15 per valve. Nordic Freight has a contract price of €12.75. Sales wants both totals for the same quantity.",
      concept: "You can name a function with `var`. A type after a parameter describes its input. The type before the arrow describes the return value. A default fills in a missing argument.",
      task: "Keep the list price calculation. Pass 12.75 as the second argument in the contract calculation.",
      hint: "Separate arguments with a comma. The second call should read `total(payload.qty, 12.75)`.",
      starter: "var total = (qty: Number, price = 15): Number ->\n  qty * price\n---\n{\n  list: total(payload.qty),\n  contract: total(payload.qty)\n}",
      solution: "var total = (qty: Number, price = 15): Number ->\n  qty * price\n---\n{\n  list: total(payload.qty),\n  contract: total(payload.qty, 12.75)\n}",
      why: "For two valves the contract saves €4.50. The default still applies wherever you call the function with just a quantity.",
      cases: [check({list:30,contract:25.5},{qty:2}),check({list:75,contract:63.75},{qty:5})],
    },
    {
      id: "types", title: "Check an order line",
      intro: "One supplier puts quantities in quotes. The order import expects a product code and a numeric quantity. Which rows meet that contract?",
      concept: "A `type` alias names a shape. The test `value is Line` returns a Boolean. It checks the current type without converting the value.",
      task: "Require a numeric `qty` in the `Line` type. Keep the product code requirement.",
      hint: 'Replace `Any` with `Number`. The string `"4"` should fail the test.',
      starter: "type Line = { sku: String, qty: Any }\n---\npayload map (row) -> row is Line",
      solution: "type Line = { sku: String, qty: Number }\n---\npayload map (row) -> row is Line",
      why: "A quantity of zero passes the type check. Whether the warehouse should pick that line is a separate business rule.",
      cases: [
        check([true,false,false],[{sku:"VLV-10",qty:4},{sku:"PMP-88",qty:"4"},{qty:1}]),
        check([false,true],[{sku:7,qty:2},{sku:"GSK-04",qty:0}]),
      ],
    },
    {
      id: "generics", title: "Use the first preference",
      intro: "A customer lists preferred invoice languages and reminder intervals in priority order. If a list is empty, the billing team uses English or 14 days.",
      concept: "A type parameter like `T` stands for a type chosen at each call. In `Array<T>` it names the item type. Reusing `T` ties the fallback and the return value to that same type.",
      task: "Return the first entry when available. Only use the fallback for an empty list.",
      hint: "Put `items[0] ??` before `fallback`. An out-of-range index gives you null.",
      starter: 'var firstOr = <T>(items: Array<T>, fallback: T): T ->\n  fallback\n---\n{\n  language: firstOr(payload.languages, "en"),\n  days: firstOr(payload.intervals, 14)\n}',
      solution: 'var firstOr = <T>(items: Array<T>, fallback: T): T ->\n  items[0] ?? fallback\n---\n{\n  language: firstOr(payload.languages, "en"),\n  days: firstOr(payload.intervals, 14)\n}',
      why: "One function can select a language code or a number of days. Each call keeps its own return type.",
      cases: [
        check({language:"de",days:14},{languages:["de","en"],intervals:[]}),
        check({language:"en",days:7},{languages:[],intervals:[7,30]}),
      ],
    },
    {
      id: "patterns", title: "Check a purchase order", uses: "lina-core/matches",
      intro: "This buyer’s purchase order references start with PO, a hyphen and four digits. Accounts payable sends invoices with an invalid reference back for correction.",
      concept: "Write a regular expression between slashes. The class `[0-9]` matches one digit. A count in braces repeats the preceding part. `matches` tests the entire string.",
      task: "Keep only references with the exact prefix `PO-` and four digits.",
      hint: "Change `{3}` to `{4}`. Keep the prefix and both slashes.",
      starter: "var reference = /PO-[0-9]{3}/\n---\npayload filter (id) -> id matches reference",
      solution: "var reference = /PO-[0-9]{4}/\n---\npayload filter (id) -> id matches reference",
      why: "A reference can pass this check and still belong to another customer. You’d need the buyer’s order data to verify that relationship.",
      cases: [
        check(["PO-4711"],["PO-4711","PO-471","po-4711","PO-47110"]),
        check(["PO-0007","PO-1042"],["SO-1042","PO-0007","PO-1042"]),
      ],
    },
    {
      id: "dates", title: "Calculate the due date", uses: "lina-core-periods/days",
      intro: "The contract says payment is due 30 calendar days after the invoice date. What happens when February has an extra day?",
      concept: "An import gives a module a local name. `Periods.days(n)` builds a period. Convert the invoice date from text to a `Date` before adding the period.",
      task: "Apply the 30-day term. The first invoice should fall due on March 1.",
      hint: "Change the argument to `Periods.days`. The same calculation also needs to work at the end of December.",
      starter: 'import Periods from "lina::core::Periods"\nvar start = payload.invoiced as Date\n---\nstart + Periods.days(14)',
      solution: 'import Periods from "lina::core::Periods"\nvar start = payload.invoiced as Date\n---\nstart + Periods.days(30)',
      why: "Adding 30 days to January 31 takes you to March 1 in a leap year and March 2 the following year. The calendar handles both.",
      cases: [check("2024-03-01",{invoiced:"2024-01-31"}),check("2025-03-02",{invoiced:"2025-01-31"}),check("2027-01-01",{invoiced:"2026-12-02"})],
    },
    {
      id: "recovery", title: "Is the stock really zero?", uses: "lina-runtime/orElse",
      intro: "A supplier reports stock as text. Sometimes the count is unavailable. If the shop reads that as zero, it stops selling products that may still be in stock.",
      concept: "`Runtime.try` takes a function with no arguments so it can run the conversion and catch a failure. `Runtime.orElse` calls the second function only if the first one fails.",
      task: "Return null for a quantity you can’t read. Keep valid numbers, including an actual zero.",
      hint: "Change the fallback function `() -> 0` to return `null`. A plain `??` can’t recover from a failed conversion.",
      starter: parse+"0\n  )\n---\npayload map quantity($)",
      solution: parse+"null\n  )\n---\npayload map quantity($)",
      why: "The shop can now tell a confirmed stockout from a missing count. It can hold the affected update for review and process the other rows.",
      cases: [check([4,null,0],["4","n/a","0"]),check([null,25],["?","25"])],
    },
  ],
};
