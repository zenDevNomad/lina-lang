import { check } from "./cases.mjs";

const schema = {
  type: "object",
  required: ["order","customer"],
  properties: { order:{type:"string"}, customer:{type:"string"}, allowSplit:{type:"boolean"} },
};
const contract = 'schema Order from "./order.schema.json" format application/json\ninput payload schema Order\n---\n';
const prices = 'import pricing from "./lib/pricing.lina"\n---\n';
const tagged = "var price = payload.price <~ { source: attributes.source }\n---\n";

export default {
  title: "Order integration", icon: "plugs-connected",
  lessons: [
    {
      id: "metadata", title: "Trace a price",
      intro: "The catalog and a contract can quote the same price. If a buyer questions the invoice, the sales team needs to know which price you used.",
      concept: "`<~` attaches metadata to a value. The price still behaves like a number. Use `.^` to read all the metadata or `.^source` to read one field.",
      task: "Keep the price and replace the null placeholder with the source stored on that price.",
      hint: "Read the metadata with `price.^source` before doing any arithmetic on the price.",
      starter: tagged+"{ price: price, source: null }",
      solution: tagged+"{ price: price, source: price.^source }",
      why: "A JSON number can’t carry that extra information. Giving the source its own field makes it available to the system that receives the price.",
      cases: [
        check({price:12.75,source:"Contract"},{price:12.75},{attributes:{source:"Contract"}}),
        check({price:12.75,source:"Catalog"},{price:12.75},{attributes:{source:"Catalog"}}),
      ],
    },
    {
      id: "modules", title: "Share a pricing rule",
      intro: "The quote and order mappings both price valves. A new contract gives the buyer 15% off the list price. You want both calculations to change together.",
      concept: "Open `lib/pricing.lina`. An `export` makes a name available outside that module. The main script imports the file as `pricing` and uses a dot to select a function.",
      task: "Apply the contract price to each quantity. The script currently uses the list price.",
      hint: "Look at the exported names in the module. Replace `pricing.list` with `pricing.contract`.",
      files: [{name:"lib/pricing.lina",text:"export var list = (qty) -> qty * 15\nexport var contract = (qty) -> list(qty) * 0.85"}],
      starter: prices+"payload map (qty) -> pricing.list(qty)",
      solution: prices+"payload map (qty) -> pricing.contract(qty)",
      why: "The module calculates the list total once per call and applies the discount. Both mappings can import that same rule.",
      cases: [check([12.75,25.5],[1,2]),check([0,51],[0,4])],
    },
    {
      id: "schemas", title: "Agree on a contract",
      intro: "A buyer accepts partial deliveries only when the order says so. Open the JSON Schema and compare the required fields with the list of properties.",
      concept: "The `schema` declaration loads the contract. The `input` line applies it to the payload. A valid order can still omit an optional field.",
      task: "Return the order number and a Boolean named `split`. Use `allowSplit` when supplied and default to false when it’s missing.",
      hint: "Use `payload.allowSplit ?? false`. In Studio, remove a required field to see the validation error.",
      files: [{name:"order.schema.json",text:JSON.stringify(schema,null,2)}],
      starter: contract+"{ order: payload.order, split: payload.allowSplit }",
      solution: contract+"{ order: payload.order, split: payload.allowSplit ?? false }",
      why: "The schema checks the shape of the order. The agreement with this buyer tells you how to interpret a missing instruction.",
      cases: [
        check({order:"SO-1042",split:false},{order:"SO-1042",customer:"0000100420"}),
        check({order:"SO-1043",split:true},{order:"SO-1043",customer:"0000100520",allowSplit:true}),
        check({order:"SO-1044",split:false},{order:"SO-1044",customer:"0000100520",allowSplit:false}),
      ],
    },
    {
      id: "debugging", title: "Find the factor of 100", uses: "lina-core/log",
      intro: "The payment report shows €7,050 for a €70.50 order. The provider sends amounts in cents. Look at the log under the result.",
      concept: "`log(label, value)` records a value and returns it unchanged. Wrap an intermediate calculation in `log` to see where the units change.",
      task: "Convert the total to euros inside the logged expression. Check the log and the result.",
      hint: "Divide `sum(payload.cents)` by 100 inside the call to `log`.",
      starter: 'var paid = log("EUR", sum(payload.cents))\n---\n{ paidEUR: paid }',
      solution: 'var paid = log("EUR", sum(payload.cents) / 100)\n---\n{ paidEUR: paid }',
      why: "The report and the log now agree with the order. Logging the total was enough to locate the conversion error without recording the buyer’s payment details.",
      cases: [check({paidEUR:70.5},[{cents:2550},{cents:4500}]),check({paidEUR:12.75},[{cents:1275}])],
    },
    {
      id: "won-products", title: "Which products sold?", uses: "lina-core/distinctBy",
      intro: "A sales report lists products from closed deals. Some deals were lost. The catalog team wants one entry per product on a won deal and treats codes as case-insensitive.",
      concept: "Decide which rows qualify before projecting any fields. Once you have the product codes, decide when two spellings should count as the same product.",
      task: "Keep only rows where `IsWon` is true. Return unique product codes in uppercase, sorted alphabetically. Return an empty list if no deals were won.",
      hint: "Start with `payload filter $.IsWon`. Map with `upper($.ProductCode)` before applying `distinctBy $` and `orderBy $`.",
      starter: "payload.ProductCode",
      solution: "var won = payload filter $.IsWon\nvar codes = won map upper($.ProductCode)\n---\ncodes distinctBy $ orderBy $",
      why: "Converting the codes first lets `vlv-10` and `VLV-10` share one catalog entry. The lost deal contributes no products.",
      cases: [
        check(["PMP-88","VLV-10"],[{ProductCode:"vlv-10",IsWon:true},{ProductCode:"GSK-04",IsWon:false},{ProductCode:"PMP-88",IsWon:true},{ProductCode:"VLV-10",IsWon:true}]),
        check(["GSK-04"],[{ProductCode:"gsk-04",IsWon:true},{ProductCode:"PMP-88",IsWon:false}]),
        check([],[{ProductCode:"VLV-10",IsWon:false}]),
      ],
    },
    {
      id: "reconcile", title: "Does the order match?", uses: "lina-core/sum",
      intro: "Sales quoted €70.50 for PO-4711. The order system returned three lines for SO-1042, including one it rejected. Does the booked amount still match the quote?",
      concept: "The payload lists net amounts in euros. Open `vars` for the quoted total and `attributes` for both references. Use the same accepted lines for the count and the total.",
      task: "Return both references, the number of accepted lines and the difference in euros. Subtract the quote from the accepted total. If no lines qualify, the total is zero.",
      hint: "Use `payload filter $.accepted` and name the result `lines`. Count with `sizeOf(lines)`. Subtract `vars.quoted` from `sum(lines.net ?? [])`.",
      starter: '{\n  order: "",\n  po: "",\n  count: sizeOf(payload),\n  difference: 0\n}',
      solution: "var lines = payload filter $.accepted\nvar booked = sum(lines.net ?? [])\n---\n{\n  order: attributes.order,\n  po: attributes.po,\n  count: sizeOf(lines),\n  difference: booked - vars.quoted\n}",
      why: "The valves and pump add up to €70.50. A zero difference confirms the amount, but the rejected line still needs attention. Both teams can now find the order by their own reference.",
      cases: [
        check({order:"SO-1042",po:"PO-4711",count:2,difference:0},
          [{sku:"VLV-10",net:25.5,accepted:true},{sku:"GSK-04",net:4.2,accepted:false},{sku:"PMP-88",net:45,accepted:true}],
          {vars:{quoted:70.5},attributes:{order:"SO-1042",po:"PO-4711"}}),
        check({order:"SO-1043",po:"PO-4712",count:1,difference:-2.25},
          [{sku:"VLV-10",net:12.75,accepted:true}],{vars:{quoted:15},attributes:{order:"SO-1043",po:"PO-4712"}}),
        check({order:"SO-1044",po:"PO-4800",count:0,difference:-45},
          [{sku:"PMP-88",net:45,accepted:false}],{vars:{quoted:45},attributes:{order:"SO-1044",po:"PO-4800"}}),
        check({order:"SO-1045",po:"PO-4801",count:1,difference:1},
          [{sku:"PMP-88",net:46,accepted:true}],{vars:{quoted:45},attributes:{order:"SO-1045",po:"PO-4801"}}),
      ],
    },
  ],
};
