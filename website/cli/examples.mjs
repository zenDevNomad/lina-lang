// Keep the files in the CLI archive in sync with its README and download checks.
import { data, workspace } from "../src/lib/workspace.mjs";
import { parcel } from "../src/lib/samples.mjs";

const manifest = data("payload", `[
  { "city": "oslo", "grams": 750 },
  { "city": "kyoto", "grams": 2000 }
]`);

export const examples = [
  parcel,
  {
    id: "flight",
    project: workspace(`output application/json
var parcels = payload.parcels
var weight = sum(parcels.kg)
---
{
  flight: attributes.flight,
  route: parcels map (p) -> upper(p.city),
  kg: weight,
  postage: weight * vars.rate
}`, [
      data("payload", `{
  "parcels": [
    { "city": "oslo", "kg": 2 },
    { "city": "lima", "kg": 4 },
    { "city": "kyoto", "kg": 5 }
  ]
}`), data("vars", { rate: 3.5 }), data("attributes", { flight: "LN-204" }),
    ], [], "postage.lina"),
    expected: {flight: "LN-204", route: ["OSLO", "LIMA", "KYOTO"], kg: 11, postage: 38.5},
  },
  {
    id: "mail",
    project: workspace(`output application/csv
---
payload map (p) -> {
  city: upper(p.city),
  kg: p.grams / 1000
}`, [manifest], [], "mail.lina"),
    expected: "city,kg\nOSLO,0.75\nKYOTO,2\n",
  },
];
