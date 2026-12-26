---
title: Using the playground
description: Run Lina locally in the browser, work with multiple inputs and files, and share a complete example.
sidebar:
  order: 7
---

The [playground](/lina/playground/) runs Lina in your browser, so you can edit a script, change its data and inspect the result without installing anything. For short exercises with hints and checked answers, start with the [interactive tutorial](/lina/tutorial/).

## Change a real message

Open [Price a mail flight](/lina/playground/#example=flight). The three input tabs give the script three separate names.

| Tab | Name in Lina | What to try |
| --- | --- | --- |
| Payload | `payload` | Change a parcel’s weight. The total and the postage both change. |
| Variables | `vars` | Set `rate` to 4. With the original 11 kg of parcels, postage changes from 38.5 to 44. |
| Attributes | `attributes` | Change `flight` to `"LN-205"`. Only the flight number changes. |

By convention, the payload is the message body, variables hold values from earlier steps, and attributes describe the message. Lina treats all three as ordinary inputs.

## Bring your own data

1. Open a tab in **Inputs**. Paste data or use **Load input from a file**. The format button below the editor controls how Lina reads the content. Use a [media type](/lina/formats/) such as `application/csv` for a spreadsheet export.
2. Use **Add named input** for another data source. If you call it `airports`, the script can read `airports` directly. Try [joining two inputs](/lina/cookbook/join-two-inputs/).
3. Use **Add project file** in the script panel for a module, schema or other resource. Give it a relative path such as `lib/prices.lina`, then use `import prices from "./lib/prices.lina"`. The [modules exercise](/lina/tutorial/#modules) includes both files.
4. Choose the output format in the script. For example, `output application/csv` writes an array of objects as rows. See [an example that writes CSV](/lina/playground/#example=mail).

An empty input is left out, unless its format is plain text. Type `null` for an explicit JSON null.

For a binary format such as Excel, Avro or Protobuf, use **Base64** to enter or inspect the bytes of an input, and **Download output** to save the result. Avro and Protobuf also need their schema or compiled descriptor as a project file.

## Run and inspect

**Auto-run** runs the script after each pause in typing. Turn it off in **Editor settings** to make several edits first, then press **Run** or <kbd>Ctrl</kbd> + <kbd>Enter</kbd> (<kbd>⌘</kbd> + <kbd>Enter</kbd> on macOS). **Stop** interrupts a run. On a phone, **Inputs** and **Script** show the result below the editor, and **Output** shows the whole result.

- **Result** shows the serialized output or a diagnostic. When a line number is available you can jump to it.
- **Tree** lets you fold JSON objects and arrays up to 256,000 characters, including repeated keys.
- **Pin result for comparison** keeps a snapshot in the current workspace. Edit the script or inputs, then open **Changes** to see removed and added lines. Unpin to clear the comparison. A shared link contains the project only.
- **Console** shows warnings and values you inspect with `log("weight", kg)`.
- **Examples** searches the library by task, function or format. Each walkthrough explains the script and suggests a change.

In an editor use <kbd>Ctrl</kbd> + <kbd>Space</kbd> for completions and <kbd>Ctrl</kbd> or <kbd>⌘</kbd> + <kbd>F</kbd> for search. Hover over a function to see its signature and open the [reference](/lina/reference/). Press <kbd>Tab</kbd> to leave the editor.

## Save or share a project

Open **Projects** using the folder beside **Examples**, or press <kbd>Ctrl</kbd> or <kbd>⌘</kbd> + <kbd>S</kbd>.

The playground keeps your latest edits until you close the tab, also when you reload the page. If you open another example or a shared link, **Restore previous workspace** brings your edits back. Save or export before you close the tab.

- **Save** stores a named copy in this browser on this site. Clearing site data removes these copies.
- **Export** downloads a JSON project with the main script, inputs, formats and files. **Import** opens a project or a single `.lina` file.
- **Share** creates a link that contains the whole project. It is not encrypted: anyone with the link can read every input and file, so replace private data first. A project that needs a link of more than 32,000 characters has to be exported instead.

The link **Try it in the playground** below an example in this documentation opens it with all its inputs and files.

## Browser limits

Your script and data stay in the browser. A script can read the standard library and the files of its project, but no local files, environment variables or network addresses. `now()` returns the time at which the run started. Functions that need a running clock are unavailable.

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
