---
title: n8n
description: Use the Lina Transform community node to map JSON items and files in self-hosted n8n workflows.
---

**Lina Transform** runs a Lina script inside self-hosted n8n 2. The node includes the WebAssembly engine used by Studio. Your data stays in the n8n process. The script has no access to the network or the host file system.

## Install the preview

This preview builds from [Lina’s source](https://github.com/zenDevNomad/lina-lang/tree/main/bindings/n8n). It targets self-hosted instances where you can install community packages manually. It is unavailable on n8n Cloud.

From the repository root, use Rust with the WebAssembly target, cargo-about and Node.js 24 to build the package.

```sh
rustup target add wasm32-unknown-unknown
cargo install --locked cargo-about --features cli
cargo run --locked -p xtask -- playground --engine-only
cd bindings/n8n
npm ci
npm pack
```

Copy the resulting `.tgz` to the host running n8n. As the user running n8n, install it in the nodes directory, adjusting the archive path as needed. The command uses the n8n installation’s copy of `n8n-workflow`.

```sh
mkdir -p ~/.n8n/nodes
cd ~/.n8n/nodes
npm install --ignore-scripts --legacy-peer-deps /path/to/n8n-nodes-lina-0.1.0.tgz
```

Restart n8n and search for **Lina Transform**. In queue mode, install the package on the workers too. For a first run, [import the sample sales order workflow](/lina/showcases/n8n-sap/).

## Choose the input

- **Each Item** runs the script once for each JSON object.
- **All Items** gives `payload` an array of all incoming JSON objects. Use this to group or total a batch.
- **File on Each Item** reads the binary field named `data` by default. Override **Input Media Type** if the file lacks the right type, for example `application/csv`.

## Try a batch

Connect an **Edit Fields** node or any other source of order lines. Choose **All Items**, paste the script into **Lina Script** and leave **Output** set to **Items**. In Studio, the array below represents the two incoming n8n items.

```json title="lines.json" test="count" input
[
  { "sku": "VLV-10", "qty": 2 },
  { "sku": "PMP-88", "qty": 1 }
]
```

```lina title="count.lina" test="count"
input payload: Array<{ sku: String, qty: Number }>
output application/json
---
{ lines: sizeOf(payload), units: sum(payload.qty) }
```

```json title="One output item" test="count" output loose
{ "lines": 2, "units": 3 }
```

## Choose the output

**Items** turns each JSON object in an array into a separate item. A single object produces one item. Other JSON values use the field `value`, and text formats such as XML use `text` and `mimeType`. Each result links to the item or batch that produced it.

**File** writes the output bytes into the binary field `data`. Set **File Name** to a name that suits the script’s output format. Use files for binary formats and when JSON decimals must pass through without conversion to JavaScript numbers.

Each run accepts up to 8 MiB of input and 8 MiB of output and has a 10-second deadline. A failing script stops the node by default. Select **Continue** in the node’s **On Error** setting to receive an item with an `error` field instead.
