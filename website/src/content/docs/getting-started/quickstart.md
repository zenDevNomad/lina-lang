---
title: Quickstart
description: Convert a scale reading from CSV to JSON, check the script, diagnose a bad row and test the result.
sidebar:
  order: 2
---

A warehouse scale sends parcel IDs and weights as CSV. The carrier needs JSON. The ID has to keep its leading zeros, and the weight has to be in kilograms.

[Open the example in the playground](/lina/playground/#example=parcel) or [install the CLI](/lina/getting-started/installation/). The download includes the files below. Open a terminal in the extracted folder to run the commands.

## Your first script

The scale sends one row per parcel. The first column holds the ID, and the second holds the weight in grams.

```csv title="parcels.csv" test="first" input
id,grams
007,750
```

Save the mapping as `parcel.lina`. The header above `---` describes the rows and chooses the output format. The expression below it maps each row to one JSON object.

```lina title="parcel.lina" test="first"
type Parcel = {
  id: String, grams: Number
}
input payload: Array<Parcel>
output application/json
---
payload map (p) -> {
  parcelId: p.id,
  weightKg: p.grams / 1000
}
```

The first command checks the script without reading any data. The second binds the CSV file to the input named `payload`. Lina recognizes CSV from the file extension.

```sh
lina check parcel.lina
lina run -f parcel.lina -i payload=parcels.csv
```

```json title="expected.json" test="first" output
[
  {
    "parcelId": "007",
    "weightKg": 0.75
  }
]
```

Every value in a CSV file is text. Because the script declares `id: String`, the ID stays `007`. Because it declares `grams: Number`, Lina reads `750` as a number that the body can divide.

## Check the data and the script

Change `750` to `750g` in the CSV file and run the script again. The input fails validation with [`LI006`](/lina/reference/error-codes/#li006) at `payload[0].grams`. The zero means the first data row. Restore `750`.

Now change `p.grams / 1000` to `p.id / 1000` in the script. Run `lina check parcel.lina`. The checker reports [`LC017`](/lina/reference/error-codes/#lc017) because division requires a number. Undo the edit before continuing.

## Test the mapping

The archive includes this test. If you created the files yourself, save the JSON above as `expected.json` and the following file as `parcel.case.yaml`.

```yaml title="parcel.case.yaml"
command: eval
module: parcel.lina
payload:
  file: parcels.csv
expect:
  json: expected.json
covers: [transforms]
```

```sh
lina test parcel.case.yaml
```

The test runs the script on `parcels.csv` and compares the result with `expected.json`. To see it fail, change the ID in `expected.json` to `7` and run the test again. To test single functions of a script, see [Testing](/lina/tools/testing/).

## Next steps

- [Check the streaming plan](/lina/guide/streaming/) with `lina stream-plan parcel.lina`. Add `--stream` to the run command to read one row at a time.
- [Add a second input](/lina/playground/#example=manifest) to look up each parcel’s destination and write an XML manifest.
- Look up how to [write CSV](/lina/formats/csv/#writing-csv) or [read XML](/lina/formats/xml/#reading-xml).
- [Practice with the interactive tutorial](/lina/tutorial/).
