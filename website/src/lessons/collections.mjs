import { check } from "./cases.mjs";

const lines = [
  {ProductCode:"VLV-10",Quantity:2},
  {ProductCode:"GSK-04",Quantity:0},
  {ProductCode:"PMP-88",Quantity:1},
];
const split = [{ProductCode:"VLV-10",Quantity:1},{ProductCode:"VLV-10",Quantity:3}];

export default {
  title: "Line items", icon: "rows",
  lessons: [
    {
      id: "projection", title: "Read a column",
      intro: "Each line of the quote has a product code.",
      concept: "On an array, `.ProductCode` collects the code from each object that has one. This is called a projection.",
      task: "Return an array of product codes. Keep repeated codes and lines with a quantity of zero.",
      hint: "Remove `[0]` to select `ProductCode` across the whole array.",
      starter: "payload[0].ProductCode",
      solution: "payload.ProductCode",
      why: "Two lines can carry the same product code, for example when the buyer requests two delivery dates. Both lines still need a place on the quote.",
      cases: [check(["VLV-10","GSK-04","PMP-88"],lines),check(["VLV-10","VLV-10"],split)],
    },
    {
      id: "map", title: "Map the order lines", uses: "lina-core/map",
      intro: "The quote calls it `ProductCode`. The order calls it `Material`. Both use the same code.",
      concept: "`map` visits each item. The function `(line) -> ...` names the current item `line`. The object you return takes its place in a new array.",
      task: "Fill `Material` from `ProductCode` on each line. Keep the requested quantity.",
      hint: "Replace the empty string with `line.ProductCode`. Use the same capitalization as in the payload.",
      starter: 'payload map (line) -> {\n  Material: "",\n  RequestedQuantity: line.Quantity\n}',
      solution: "payload map (line) -> {\n  Material: line.ProductCode,\n  RequestedQuantity: line.Quantity\n}",
      why: "Each source line now has a matching order line. If the systems used different product numbers, you’d need a lookup as well.",
      cases: [
        check([{Material:"VLV-10",RequestedQuantity:2},{Material:"GSK-04",RequestedQuantity:0},{Material:"PMP-88",RequestedQuantity:1}],lines),
        check([{Material:"VLV-10",RequestedQuantity:1},{Material:"VLV-10",RequestedQuantity:3}],split),
      ],
    },
    {
      id: "filter", title: "Pick what’s needed", uses: "lina-core/filter",
      intro: "The warehouse skips lines with a quantity of zero.",
      concept: "`filter` keeps the items for which the function returns true. Projecting a field when there are no matches gives you `null`. Use `?? []` to return an empty array.",
      task: "List the codes for lines with a positive quantity. Return an empty array if there’s nothing to pick.",
      hint: "Check `line.Quantity > 0` before selecting the product codes.",
      starter: "(payload filter (line) -> line.Quantity >= 0)\n  .ProductCode ?? []",
      solution: "(payload filter (line) -> line.Quantity > 0)\n  .ProductCode ?? []",
      why: "The warehouse receives a list even when there’s nothing to pick.",
      cases: [check(["VLV-10","PMP-88"],lines),check([],[lines[1]]),check(["VLV-10","VLV-10"],split)],
    },
    {
      id: "shorthand", title: "Number the lines", uses: "lina-core/map",
      intro: "On the printed quote the first product is line 1. In an array its index is 0.",
      concept: "In a short `map` expression, `$` is the current item and `$$` is its index. Inside a quoted string, `$(…)` inserts the value of an expression into the text.",
      task: "Start the numbering at one. Keep the product code after the dot.",
      hint: "Change `$($$)` to `$($$ + 1)`. The equivalent named function starts with `(line, i) ->`.",
      starter: 'payload map "$($$). $($.ProductCode)"',
      solution: 'payload map "$($$ + 1). $($.ProductCode)"',
      why: "These numbers describe positions on a page. If the buyer rearranges the quote, the positions change. To match updates later, keep the source line ID too.",
      cases: [check(["1. VLV-10","2. GSK-04","3. PMP-88"],lines),check(["1. VLV-10","2. VLV-10"],split)],
    },
    {
      id: "ordering", title: "Check each product once", uses: "lina-core/orderBy",
      intro: "The catalog needs each product code only once.",
      concept: "`orderBy` sorts by the value you return. `distinctBy` keeps the first item for each distinct key. The key can be a field like `$.ProductCode` or the whole item `$`.",
      task: "Keep the codes in alphabetical order and remove repeated entries.",
      hint: "You already have strings. Append `distinctBy $` to compare each entire code.",
      starter: "(payload orderBy $.ProductCode).ProductCode",
      solution: "(payload orderBy $.ProductCode).ProductCode distinctBy $",
      why: "You removed duplicates from the catalog checklist. Doing that to the order itself would have lost a line and its quantity.",
      cases: [check(["GSK-04","PMP-88","VLV-10"],[...lines,lines[0]]),check(["VLV-10"],split)],
    },
    {
      id: "flat-map", title: "Keep the parent order", uses: "lina-core/flatMap",
      intro: "A buyer sends several orders together. Each has its own list of items. The warehouse wants one row per item and needs to know which order each row belongs to.",
      concept: "The inner `map` can still read `order` from the outer function. The outer `map` gives you a list of lists. `flatMap` joins those lists into one array.",
      task: "Change the outer operation to return a flat list. Keep the order number and product code on every row.",
      hint: "Replace only the first `map` with `flatMap`. The inner function still returns one object per item.",
      starter: "payload map (order) ->\n  order.items map (item) -> {\n    order: order.id, sku: item.sku\n  }",
      solution: "payload flatMap (order) ->\n  order.items map (item) -> {\n    order: order.id, sku: item.sku\n  }",
      why: "The same valve appears on two orders. Keeping the order number on the row lets the warehouse tell them apart. An empty order contributes no rows.",
      cases: [
        check([{order:"SO-1042",sku:"VLV-10"},{order:"SO-1042",sku:"PMP-88"},{order:"SO-1043",sku:"VLV-10"}],
          [{id:"SO-1042",items:[{sku:"VLV-10"},{sku:"PMP-88"}]},{id:"SO-1043",items:[{sku:"VLV-10"}]}]),
        check([{order:"SO-90",sku:"GSK-04"}],[{id:"SO-89",items:[]},{id:"SO-90",items:[{sku:"GSK-04"}]}]),
      ],
    },
  ],
};
