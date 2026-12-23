---
title: Using the playground
description: Run Lina locally in the browser, work with multiple inputs and files, and share a complete example.
sidebar:
  order: 7
---

The [playground](/lina/playground/) runs Lina in a worker in your browser. You can edit the script, change the data and inspect the result without installing the CLI. For short exercises with hints and checked answers, start with the [interactive tutorial](/lina/tutorial/).

## Change a real message

Open [Price a mail flight](/lina/playground/#example=flight). The three input tabs give the script three separate names.

| Tab | Name in Lina | What to try |
| --- | --- | --- |
| Payload | `payload` | Change a parcel’s weight. The total and the postage both change. |
| Variables | `vars` | Set `rate` to 4. With the original 11 kg of parcels, postage changes from 38.5 to 44. |
| Attributes | `attributes` | Change `flight` to `"LN-205"`. Only the flight number changes. |

These names are ordinary inputs. By convention, the payload is the message body, variables hold values from earlier steps, and attributes describe the message. A `var` in your script binds a local value.

Here is a smaller version you can run in the playground or with the CLI.

```json test="flight" input title="payload.json"
{ "parcels": [{ "kg": 2 }, { "kg": 4 }, { "kg": 5 }] }
```

```json test="flight" input="vars" title="vars.json"
{ "rate": 3.5 }
```

```json test="flight" input="attributes" title="attributes.json"
{ "flight": "LN-204" }
```

```lina test="flight" title="postage.lina"
output application/json
var kg = sum(payload.parcels.kg)
---
{ flight: attributes.flight, postage: kg * vars.rate }
```

```json test="flight" output title="Output"
{
  "flight": "LN-204",
  "postage": 38.5
}
```

```sh
lina run -f postage.lina -i payload=payload.json -i vars=vars.json -i attributes=attributes.json
```

## Bring your own data

1. Open a tab in **Inputs**. Paste data or use **Load input from a file**. The format button below the editor controls how Lina reads the content. Use a [media type](/lina/formats/) such as `application/csv` for a spreadsheet export.
2. Use **Add named input** for another data source. If you call it `airports`, the script can read `airports` directly. Try [joining two inputs](/lina/cookbook/join-two-inputs/).
3. Use **Add project file** in the script panel for a module, schema or other resource. Give it a relative path such as `lib/prices.lina`, then use `import prices from "./lib/prices.lina"`. The [modules exercise](/lina/tutorial/#modules) includes both files.
4. Choose the output format in the script. For example, `output application/csv` writes an array of objects as rows. See [an example that writes CSV](/lina/playground/#example=mail).

An empty input is omitted unless you choose plain text. For an explicit JSON null, type `null`. The Base64 option lets you inspect or enter binary bytes. **Download output** saves the decoded bytes. Excel workbooks, Avro data and Protobuf messages use binary formats. Include any required schema or compiled descriptor in the project.

## Run and inspect

**Auto-run** evaluates after a short pause. Turn it off to make several edits, then use **Run** or <kbd>Ctrl</kbd> + <kbd>Enter</kbd> (<kbd>⌘</kbd> + <kbd>Enter</kbd> on macOS). Press **Stop** to interrupt a run. On a phone, **Inputs** and **Script** show the result below the editor. Choose **Output** to inspect the whole result. **Editor settings** contains the example guide, line wrapping and auto-run controls.

- **Result** shows the serialized output or a diagnostic. When a line number is available you can jump to it.
- **Tree** lets you fold JSON objects and arrays up to 256,000 characters, including repeated keys.
- **Pin result for comparison** keeps a snapshot in the current workspace. Edit the script or inputs, then open **Changes** to see removed and added lines. Unpin to clear the comparison. A shared link contains the project only.
- **Console** shows warnings and values you inspect with `log("weight", kg)`.
- **Examples** searches the library by task, function or format. Each walkthrough explains the script and suggests a change.

In an editor use <kbd>Ctrl</kbd> + <kbd>Space</kbd> for completions and <kbd>Ctrl</kbd> or <kbd>⌘</kbd> + <kbd>F</kbd> for search. Hover over a function to see its signature and open the [reference](/lina/reference/). Press <kbd>Tab</kbd> to leave the editor.

## Save or share a project

Open **Projects** using the folder beside **Examples**, or press <kbd>Ctrl</kbd> or <kbd>⌘</kbd> + <kbd>S</kbd>.

The playground keeps your latest edits, including inputs and files, in this tab’s session storage. Reloading restores the draft. Opening another example or shared link opens that project. Use **Restore previous workspace** to return to your edits. Save or export before closing the tab, especially if your browser blocks storage.

- **Save** stores a named copy in this browser on this site. Clearing site data removes these copies.
- **Export** downloads a JSON project with the main script, inputs, formats and files. **Import** opens a project or a single `.lina` file.
- **Share** creates a snapshot in the link fragment after `#workspace=`. The link uses Base64 encoding and provides no encryption. Anyone with the link can read every input and file, and the URL may be saved in browser history. Replace private data before sharing. For links over 32,000 characters, use a project export.

A documentation link called **Try it in the playground** opens a complete example, including any extra inputs and module files. Examples that need CLI options, a system clock or the unit test runner have [command-line instructions](/lina/tools/cli/) instead.

## Browser limits

The site serves the engine and page assets. Execution stays in the browser. The script can read the files supplied with the project and bundled modules. It cannot browse local files, read environment variables or make network requests. The page supplies a timestamp for `now()`. Functions that require a running clock are unavailable.

| Resource | Playground limit |
| --- | --- |
| Run time | 5 seconds after the engine loads |
| Evaluation steps | 5 million |
| Call depth | 500 |
| Strings | 4 MiB each |
| Items per collection | 200,000 |
| Evaluator memory budget | 64 MiB |
| Output | 2 MiB |
| File import | 4 MiB per file |
| Project | 64 inputs including the standard tabs, 64 additional files |

For larger jobs or streaming, [download the CLI](/lina/download/). To embed the engine in your own application, see [WebAssembly](/lina/embedding/webassembly/).
