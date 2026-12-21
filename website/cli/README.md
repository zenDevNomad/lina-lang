# Lina CLI preview

This folder includes the Lina command, the Lina language server, three
examples with their input files, and license notices.

[Verify the signature](https://lina.ralsr.de/getting-started/installation/#verify-a-download)
before running either tool. The Lina project signs the archive and each
executable with GitHub artifact attestations. The macOS executables also
carry Maximilian Ralser’s Apple Developer ID signature. See the
[download page](https://lina.ralsr.de/download/) for platform
instructions. Open a terminal in this extracted folder to try the examples.

`lina --version` and `lina-lsp --version` report the same source revision.
Compare it with the first 12 characters of the commit on the download page.
Keep the notices with the binaries when redistributing them. The two
`THIRD-PARTY-LICENSES` files cover Rust crates. `COPYRIGHT-library.html`
covers the Rust standard library. The archive also includes the runtime
notices for your platform.

If you haven't added Lina to your PATH, use `./lina` on macOS and Linux
or `.\lina.exe` in PowerShell wherever the examples say `lina`.

## Run one expression

```sh
lina --version
lina run 'sum([2, 5, 8])'
```

You should see `15`. The number is the value of the expression.

## Convert a scale reading

```sh
lina check parcel.lina
lina run -f parcel.lina -i payload=parcels.csv
```

The first column is a string, so the parcel ID keeps its leading zeros.
The second is a number. The mapping divides the weight by 1,000.

```json
[{"parcelId":"007","weightKg":0.75}]
```

Run `lina test parcel.case.yaml` to compare the result with `expected.json`.

Change `750` to `750g` in `parcels.csv` and run the script again.
Lina points to `[0].grams` in the input.

## Recreate Special Delivery

```sh
lina run -f mail.lina -i payload=parcels.json
```

The `-f` option selects the script. The `-i` option binds a file to a name.
In this example, `payload` is an array of two parcels. The script maps each
one to a row, uppercases the city, and divides grams by 1,000.

```csv
city,kg
OSLO,0.75
KYOTO,2
```

Add another parcel to `parcels.json` and run the command again.

## Combine a payload, variables and attributes

```sh
lina run -f postage.lina -i payload=payload.json -i vars=vars.json -i attributes=attributes.json
```

The three parcels weigh 11 kilos. Postage is 38.5 at the supplied rate.
Set `rate` in `vars.json` to 4 and run it again. Postage becomes 44.
Changing `flight` in `attributes.json` updates the flight number independently.

## Explore

- Review commands with `lina --help` and `lina run --help`.
- For editor integration, set the language server command to `lina-lsp`.
- [Open the interactive tutorial](https://lina.ralsr.de/tutorial/)
- [Look up a function](https://lina.ralsr.de/reference/)
- [Read the CLI reference](https://lina.ralsr.de/tools/cli/)
