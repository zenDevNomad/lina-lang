import { check } from "./cases.mjs";

const open = [
  {id:"INV-81",currency:"EUR",amount:70.5},
  {id:"INV-82",currency:"USD",amount:45},
  {id:"CR-12",currency:"EUR",amount:-10},
];
const extra = [{id:"INV-93",currency:"CHF",amount:40},{id:"INV-94",currency:"CHF",amount:80}];
const accounts = [
  {Id:"001000000000101",CustomerNumber__c:"0000100420"},
  {Id:"001000000000102",CustomerNumber__c:"0000100520"},
];

export default {
  title: "Account balances", icon: "chart-bar",
  lessons: [
    {
      id: "reduce", title: "Apply a credit", uses: "lina-core/reduce",
      intro: "Finance has an open invoice for €70.50 and a credit note for €10. Both belong to the same customer. What’s the outstanding balance?",
      concept: "`reduce` carries a value from one item to the next. In `(row, total = 0)`, the first argument is the current row. The second holds the running total and starts at zero.",
      task: "Add each signed amount to the running total. All rows here share one currency. An empty list should give zero.",
      hint: "Replace the constant one with `row.amount`. The credit already has a minus sign.",
      starter: "payload reduce (row, total = 0) ->\n  total + 1",
      solution: "payload reduce (row, total = 0) ->\n  total + row.amount",
      why: "The credit brings the balance down to €60.50. For a simple sum, `sum(payload.amount ?? [])` also works. Use `reduce` when each step needs its own rule.",
      cases: [check(60.5,[open[0],open[2]]),check(120,extra),check(0,[])],
    },
    {
      id: "group", title: "Separate the currencies", uses: "lina-core/groupBy",
      intro: "The next statement includes a US dollar invoice. What would one total for euros and dollars mean without an exchange rate?",
      concept: "`groupBy` turns an array into an object. Each distinct key becomes a field. Its value is an array of all the original rows with that key.",
      task: "Group the entries by currency. Keep the invoice and credit details in each group.",
      hint: "Change the key after `groupBy` from `$.id` to `$.currency`.",
      starter: "payload groupBy $.id",
      solution: "payload groupBy $.currency",
      why: "The EUR group contains the invoice and its credit. The USD group has one row, so you can use the same calculation on both groups.",
      cases: [check({EUR:[open[0],open[2]],USD:[open[1]]},open),check({CHF:extra},extra)],
    },
    {
      id: "map-object", title: "Total each currency", uses: "lina-core/mapObject",
      intro: "Finance wants a balance beside each currency code. The current report shows how many entries there are.",
      concept: "`mapObject` visits each field and passes its value and key to a function. The function returns an object. Parentheses in `(code)` use the value of the variable as a field name.",
      task: "Keep the currency codes as keys. Replace each count with the sum of that group’s amounts.",
      hint: "Each group is an array. Select `rows.amount` and pass it to `sum`.",
      starter: "var groups = payload groupBy $.currency\n---\ngroups mapObject (rows, code) -> {\n  (code): sizeOf(rows)\n}",
      solution: "var groups = payload groupBy $.currency\n---\ngroups mapObject (rows, code) -> {\n  (code): sum(rows.amount)\n}",
      why: "The credit reduced the euro balance. It had no effect on the dollar balance because you grouped the rows before adding them.",
      cases: [check({EUR:60.5,USD:45},open),check({CHF:120},extra)],
    },
    {
      id: "pluck", title: "Turn keys into rows", uses: "lina-core/pluck",
      intro: "The balances are ready for a spreadsheet. Each currency code is still a field name. How do you get the codes into a column?",
      concept: "`pluck` visits an object’s fields in order. Like `mapObject`, it gets the value first and the key second. It collects each returned value in an array.",
      task: "Add a field named `currency` to each row. Use the key as its value and keep the balance.",
      hint: "The parameter `code` holds the key. Add `currency: code,` before the balance.",
      starter: "payload pluck (amount, code) -> {\n  balance: amount\n}",
      solution: "payload pluck (amount, code) -> {\n  currency: code,\n  balance: amount\n}",
      why: "Each row now carries its own currency. Someone can sort the spreadsheet by balance and still see what each figure means.",
      cases: [check([{currency:"EUR",balance:60.5},{currency:"USD",balance:45}],{EUR:60.5,USD:45}),check([{currency:"CHF",balance:120}],{CHF:120})],
    },
    {
      id: "join", title: "Match the right account", uses: "lina-prelude/indexBy",
      intro: "Sales identifies an account by `AccountId`. Finance uses a customer number. Open `accounts` to see how the two IDs relate. One account is still waiting for a number.",
      concept: "`indexBy` builds a lookup from an array. Each account has a unique `Id` here. Use `byId[key]` to find an account. A missing key gives you null.",
      task: "Keep each `AccountId`. Fill `SoldToParty` from the matching account’s `CustomerNumber__c`. Leave it null if there’s no match.",
      hint: "Use `byId[row.AccountId]` to find the record, then select `.CustomerNumber__c`.",
      starter: "var byId = indexBy(accounts, (a) -> a.Id)\n---\npayload map (row) -> {\n  AccountId: row.AccountId,\n  SoldToParty: null\n}",
      solution: "var byId = indexBy(accounts, (a) -> a.Id)\n---\npayload map (row) -> {\n  AccountId: row.AccountId,\n  SoldToParty: byId[row.AccountId].CustomerNumber__c\n}",
      why: "The unmatched row still carries its account ID. The team can hold that order and retry the lookup once finance assigns a number.",
      cases: [
        check([{AccountId:"001000000000102",SoldToParty:"0000100520"},{AccountId:"001000000000103",SoldToParty:null}],
          [{AccountId:"001000000000102"},{AccountId:"001000000000103"}],{accounts}),
        check([{AccountId:"001000000000101",SoldToParty:"0000100420"},{AccountId:"001000000000101",SoldToParty:"0000100420"}],
          [{AccountId:"001000000000101"},{AccountId:"001000000000101"}],{accounts:[accounts[0]]}),
      ],
    },
    {
      id: "pipeline", title: "Choose two follow-ups", uses: "lina-core/orderBy",
      intro: "A colleague has time for two calls. Start with the oldest overdue invoices and leave invoices under dispute with the review team.",
      concept: "Each operation can use the result of the previous one. Name intermediate results in the header. To inspect one, temporarily return its name below `---`.",
      task: "The script already excludes disputed invoices and sorts by due date. Return the first two invoice IDs in that order.",
      hint: "Apply the inclusive range `[0 to 1]` to `oldest` before selecting `.id`.",
      starter: "var ready = payload filter ($.disputed == false)\nvar oldest = ready orderBy $.due\n---\noldest.id",
      solution: "var ready = payload filter ($.disputed == false)\nvar oldest = ready orderBy $.due\n---\noldest[0 to 1].id",
      why: "Filtering first keeps a disputed invoice from taking one of the two places. These dates sort as text because they all use the same year-month-day format.",
      cases: [
        check(["INV-81","INV-82"],[{id:"INV-93",due:"2026-03-05",disputed:false},{id:"INV-82",due:"2026-02-02",disputed:false},{id:"INV-81",due:"2026-01-30",disputed:false},{id:"INV-74",due:"2026-01-12",disputed:true}]),
        check(["INV-90","INV-86"],[{id:"INV-86",due:"2026-02-28",disputed:false},{id:"INV-90",due:"2026-02-12",disputed:false}]),
      ],
    },
  ],
};
