# Lina Transform for self-hosted n8n

The `n8n-nodes-lina` community package runs [Lina](https://lina.ralsr.de/) in n8n 2. It includes the WebAssembly engine, so the n8n host needs no Lina executable or network connection to run a mapping. This is a self-hosted preview.

## Install an archive

As the user who runs n8n, install the package in the instance’s nodes directory. The default directory is shown here. The package uses the host’s copy of `n8n-workflow`.

```sh
mkdir -p ~/.n8n/nodes
cd ~/.n8n/nodes
npm install --ignore-scripts --legacy-peer-deps /path/to/n8n-nodes-lina-0.1.0.tgz
```

Restart n8n. In queue mode install the same archive on each worker. Import [the sample workflow](examples/sap-order.json), execute it and inspect **Lina Transform**. It prepares two order lines for SAP S/4HANA without contacting SAP.

## Use the node

Paste a script into **Lina Script**. Each run binds the selected input to `payload`.

- **Each Item** runs once per JSON object. **All Items** runs once for the array of objects.
- **File on Each Item** reads the selected binary field. Set **Input Media Type** if the file metadata is wrong.
- **Items** returns a separate item for each element of a JSON array, wraps scalar values in `value`, and returns text formats as `text` and `mimeType`.
- **File** stores the exact bytes under `binary.data`. Use files for binary formats and for numbers that cannot round-trip through JavaScript.
- The default error behavior stops the node. **Continue** emits an item with an `error` field linked to its input.

The node uses a worker per execution. Each script run has a 10-second deadline, 8 MiB each for input and output, 5 million evaluation steps, a 128 MiB engine memory budget, 100,000 collection entries and a JSON nesting depth of 256. Scripts cannot read host files or call external services.

## Build from the repository

With Rust, cargo-about and Node.js 24 installed, run these commands from the repository root.

```sh
rustup target add wasm32-unknown-unknown
cargo run --locked -p xtask -- playground --engine-only
cd bindings/n8n
npm ci
npm test
npm pack
```

The archive includes the component, worker, engine, third-party notices and sample workflow. The node tests use the packaged engine and a small execution context. For a full smoke test, install the archive in a clean instance, import the workflow and check that one item contains the order reference `SO-1042` and two entries in `_Item`.
