# Lina website

[Main site](https://lina.ralsr.de/) · [Studio](https://lina.ralsr.de/playground/) · [Tutorial](https://lina.ralsr.de/tutorial/) · [Reference](https://lina.ralsr.de/reference/) · [Downloads](https://lina.ralsr.de/download/)

Astro builds the application pages and Starlight builds the documentation. Caddy serves the static output on Railway. No application server, database or server-side script evaluation is required. Each editor starts a dedicated Web Worker running the Rust engine compiled to WebAssembly. The home page never starts that worker.

## Build and test

Start at the repository root with the pinned Rust toolchain, Node.js 22.23.4 or newer and npm. Install `cargo-about` to include third-party notices when building for publication.

```sh
rustup target add wasm32-unknown-unknown
cargo run --locked -q -p xtask -- playground --engine-only --smoke
cargo run --locked -q -p xtask -- website
cd website
npm run dev
```

Open `http://localhost:4321/lina/`. The website task installs locked dependencies, builds the CLI and the site, checks generated pages, links and browser examples, and runs the documentation examples with the CLI. For a first documentation-only edit you can run `npm ci` and `npm run dev` without building the engine.

| Command in `website/` | Purpose |
| --- | --- |
| `npm run generate` | Rebuild the function pages, the changelog and the data behind them. |
| `npm run build` | Build `dist` for the local documentation base `/lina/`. |
| `npm run build:railway` | Build the root paths and canonical links for Railway. |
| `npm run preview` | Serve the last Pages build locally. |
| `npm run check` | Verify the generated pages, the project terms, the built links and the examples. |
| `npm run typecheck` | Check Astro components and TypeScript. |
| `npm run test:examples` | Compare the examples of the pages and Studio with the native CLI. Pass `-- tools/` to select pages. |
| `npm run test:engine` | Run the course, examples, browser links and reference against WebAssembly. |
| `npm run test:browser` | Exercise the last build in Chrome. Includes keyboard, small-screen, accessibility and editor tests. |

For commands that run Lina, export `LINA_BIN="$PWD/../target/release/lina"` or put `lina` on PATH.

`npm run test:browser` uses the system Chrome channel. For coverage in all three engines, run `npx playwright install firefox webkit` once and then `npx playwright test`. The suite fulfills requests from `dist` without a dev server. To test a deployed build, set `TEST_SITE` to its full root URL including the trailing slash. The build in `dist` must match the target site.

## Refresh the benchmark reports

Keep results together by Lina version. Before replacing the current results, copy
`benchmarks.json` and any associated `load-benchmarks.json` and `small-requests.json`
from `src/generated/` to `src/generated/benchmarks/<version>/`. Import that set
in `src/benchmarks.mjs` and add it after the current report. The first entry
serves the overview at /benchmarks/ and separate reports at /benchmarks/cli/
and /benchmarks/flows/. Each archive keeps the same structure under
`/benchmarks/<version>/`. Switching reports preserves the selected release. Set `inlinePlans` to match the measured
connector’s execution model. Each serial snapshot records the size of the streaming
input. Use `load: null` and `requests: null` if the concurrent studies have not
been run against the same executable. The latest page links to those studies under
the release they measured. Record relevant test conditions on the snapshot.

To check streaming independently, run `python3 website/scripts/check-streaming.py`
from the repository root on macOS or Linux with Node.js and the two streaming
CLIs on PATH. It pauses a named pipe after 8 MB, verifies the complete rows
already written and checks the final array against the input. This check uses
the latest snapshot’s scripts and does not update the recorded measurements.

To reproduce the 0.2.0 run, use this repository’s main branch with the
[tool versions on the report](https://lina.ralsr.de/benchmarks/0.2.0/cli/#methodology),
Java 17, Node.js, Python 3 and the connector’s Maven dependencies. Put the
commands, including `vector`, on PATH or set `VECTOR_BIN` to the Vector executable.
From the root of this repository, run

```sh
tools=$(mktemp -d)
npm install --prefix "$tools" jsonata@2.3.3
export JSONATA_PATH="$tools/node_modules/jsonata/jsonata.js"
export MULE_CONNECTOR_DIR="$tools/connector"
git clone --branch v0.2.0 --depth 1 https://github.com/zenDevNomad/mule-lina-connector.git "$MULE_CONNECTOR_DIR"
git -C "$MULE_CONNECTOR_DIR" rev-parse HEAD # 005702d42a8df429011362fa01d1bbbd8297ae1e
node website/scripts/run-benchmarks.mjs --with-mule "$tools/benchmarks.json"
node website/scripts/run-load-benchmarks.mjs --smoke "$tools/load-smoke.json"
```

For a publishable load study, omit `--smoke` and use a separate results file.
Run both studies on the same machine and record the power and workload conditions.
The full suite checks the bundled worker’s SHA-256 digest and uses that exact
executable as the CLI. The serial harness copies the connector unchanged into a
temporary directory. Both sort flows select the three output fields before sorting.
Both CSV readers stream. The event declares `application/csv; streaming=true`,
the connector uses `streaming="true"`, and Transform Message uses `deferred=true`.
The CLI uses the default JSON writer. Both flows drain the entire result before
the timer stops.
The snapshot records the exact component that ran. A locally changed flow
has no connector commit link, even when the worker is a published binary.

The site serves each report at a versioned URL under `/benchmarks/<version>/`.
The raw timings are in `benchmarks.json`. Releases with additional measurements
also have `load-benchmarks.json` or `small-requests.json`. The archive keeps
those links working when a new release becomes current.

The small-request chart uses a separate paired study. To refresh it, run
`node website/scripts/import-small-requests.mjs <experiment>` from the repository
root. The importer reads order arrays in `trials/` and single values in
`documents/trials/`. It verifies the four rounds for each of the 42 cases
and keeps per-round measurements in the JSON download. Include `-before.json`
trials for every case and round to offer the optional pre-optimization baseline,
or omit them all. For a version without the study, set `requests: null` in
the report list. The build rejects results from a different executable.

Verify the generated pages from the repository root.

```sh
cd website
npm run build
npm run check
npm run test:browser -- --grep 'benchmark|scaling and matrix'
```

The load runner writes to a partial file until all eight runs finish. Use
`--smoke` with a separate output path for a quick check. A smoke run cannot
supply a published report.

## The home page

- `src/lib/home.mjs` describes how values move from input to output, the two errors and repairs, the format examples and the runtimes. The engine tests run these examples. The five command-line comparisons use non-streaming jobs from the current [benchmark report](#refresh-the-benchmark-reports).
- `src/client/home.ts` connects the examples to the controls and animates the benchmark bars for the measured times.
- `src/client/machine.ts` draws the mark and the changing shapes in WebGL. `src/client/hero.ts` plays the sequence once and handles pause and replay. Reduced motion starts on the last frame. Browsers without WebGL display `src/components/Mark.astro`.
- `node scripts/preview-image.mjs` renews `public/og.png`, the preview image for links. Build with `SITE_BASE=/` and serve the result with `npx astro preview` first.

Earlier versions of the home page are in [`deprecated/`](deprecated/README.md).

## Change an exercise or example

- `src/lessons/` contains the chapter sequence, explanations, starter scripts, solutions and fixed inputs. Each lesson needs a stable ID, an unsolved starter that runs, and an expected output for each case. Give every lesson at least two inputs that require different results so a constant answer cannot pass. Inline backticks display code.
- `src/lib/samples.mjs` contains the introductory projects. The home page explains the `warehouse`, `erp` and `stock` projects.
- `scripts/library.mjs` adds examples from `scripts/library.md` and selected tutorial solutions to Studio. Edit the lessons to change the scripts and inputs in the Orders category.
- `cli/examples.mjs` lists the examples bundled with the CLI. Studio, the quickstart and CLI downloads share `parcel.lina`.
- `src/lib/workspace.mjs` defines the project and its link format. A `#workspace=` fragment is a base64url-encoded UTF-8 project. Anyone with the link can read the entire project.
- `src/client/engine.ts` handles worker startup, cancellation and timeouts. `src/client/engine.worker.ts` loads the engine. An edit supersedes any pending calculation.

## Publish the site

The production service is named `lina` in the `lina` Railway project. The Docker image only includes Caddy, its configuration and the files staged under `public/`. Never point `railway up` at the repository root. Build locally in `website/` and stage into a new directory.

```sh
export LINA_BIN="$PWD/../target/release/lina"
npm run build:railway
npm run check
npm run typecheck
npm run test:examples
npm run test:browser
stage=$(mktemp -d)
npm run stage -- "$stage" --published
cd "$stage"
railway link --project lina --environment production --service lina
railway status
railway up --environment production --service lina --ci
railway service status
```

For a web-only update, `--published` fetches the five signed archives and their Rust source archive. For a new release, omit it to use `../target/downloads/`. Staging checks the hashes in `src/generated/downloads.json` and uses an authenticated GitHub CLI to verify the signatures on the archives and browser engine. Use the same signed `playground/lina.wasm` for website-only updates. Stage a new engine only after updating the manifest and signing its digest. The page and the archives deploy together. The manifest records the full source commit. The filename and `lina --version` use the first 12 characters.

Staging hashes the inline scripts in the built HTML and writes the content security policy into the staged Caddyfile. The policy permits local scripts, those exact inline scripts and WebAssembly compilation. The standalone preview tests use the same policy. If the HTML or scripts change, stage the site again.

The Railway domain targets port 8080. The service sets `PORT=8080` for the `/health` check. It uses one replica, idle sleeping, 0.1 vCPU and 125,000,000 bytes of memory. Resource limits do not cap transfer charges. There is no build farm or extra storage service. The separate GitHub Pages workflow builds on pushes to `main` and links to the same Railway downloads.

### Package the website downloads

Start at the clean release tag on the signing Mac. Use Python 3.11+, the
pinned Rust toolchain, Node, `gh` and `cargo-about`. Run these commands
from the repository root in a fresh checkout. Reuse the release's Linux
and macOS tools after checking their build provenance against the tag.

```sh
set -eu
repo=zenDevNomad/lina-lang
revision=$(git rev-parse HEAD)
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n1)
tag="v$version"
test "$(git rev-parse "$tag^{commit}")" = "$revision"
for target in aarch64-apple-darwin x86_64-apple-darwin \
  x86_64-unknown-linux-musl aarch64-unknown-linux-musl; do
  name="lina-$version-$target"
  dir="target/$target/dist"
  mkdir -p "$dir"
  gh release download "$tag" -R "$repo" -p "$name.tar.gz" -D "$dir"
  gh attestation verify "$dir/$name.tar.gz" --repo "$repo" \
    --cert-identity "https://github.com/$repo/.github/workflows/release.yml@refs/tags/$tag" \
    --source-digest "$revision"
  tar -xzf "$dir/$name.tar.gz" -C "$dir" --strip-components=1 "$name/lina" "$name/lina-lsp"
done
```

The website's Windows archive uses the GNU target. With MinGW-w64 and
`cargo-auditable` installed, build that pair at the same commit.

```sh
rustup target add x86_64-pc-windows-gnu
python3 website/scripts/package-downloads.py --build-only x86_64-pc-windows-gnu
```

On the Mac, set `APPLE_SIGNING_IDENTITY` to the Developer ID Application
identity for team `H5URHZH4HJ`. Sign the binaries before packaging. The
private key stays in the local Keychain.

```sh
for target in aarch64-apple-darwin x86_64-apple-darwin; do
  for tool in lina lina-lsp; do
    codesign --force --options runtime --timestamp --identifier "me.ralser.$tool" \
      --sign "$APPLE_SIGNING_IDENTITY" "target/$target/dist/$tool"
  done
done
```

Build the playground engine and its notices with `cargo run -p xtask -- playground --engine-only`.
If you built the Windows tools on another host, copy the two `.exe` files to `target/x86_64-pc-windows-gnu/dist/` and compare their hashes with the originals. The packaging script checks
both version markers against the checkout and includes the examples, crate
licenses and [native runtime notices](../packaging/notices/README.md).

```sh
python3 website/scripts/package-downloads.py --package-only
(cd target/downloads && shasum -a 256 -c SHA256SUMS)
```

Test the archives and commit `src/generated/downloads.json`
with any changes to the download page. Keep the archives under
`target/downloads/`. The source archive contains the Rust workspace from the same commit, without Git history.
To rebuild the tools from the extracted directory, run `cargo build --locked --profile dist -p lina-cli -p lina-lsp`.
Set `LINA_GIT_COMMIT` to the manifest revision to include the original version stamp.

Use a new revision for each build. Production caches versioned archives as immutable.

### Sign the downloads

Review the manifest against the files you tested. On `main`, run
[Sign reviewed Lina downloads](../.github/workflows/sign-downloads.yml)
before staging. This workflow signs the six archive hashes, the ten
individual program hashes and the browser engine hash in one GitHub
artifact attestation. Its custom predicate records the approved manifest.
The signing job accepts no files or digests as workflow inputs.

```sh
gh workflow run sign-downloads.yml --ref main
```

After the run succeeds, follow [Publish the site](#publish-the-site).
The command on the [download page](https://lina.ralsr.de/download/) to verify the signature
applies to both archived and extracted files. Check the notarization and
Authenticode status on the download page for each release.

Run `node website/scripts/check-download.mjs target/downloads` on a matching
host to test the install commands in a temporary home. After deployment,
run [Check published CLI downloads](../.github/workflows/check-downloads.yml) on
`main` in GitHub Actions. It verifies all five downloads on their respective
operating systems and CPUs. Each job checks the archive signature and checksum, runs the same
commands as the download page, verifies both installed signatures, versions and notices,
starts the language server and runs all three bundled examples and the parcel test. The installed CLI
then runs the conformance suite in `tests/conformance/cli`.

## Writing pages

Pages are Markdown (or MDX) files under `src/content/docs/`. `src/sidebar.mjs` lists them. The site covers the command line, the connector, Quarkus and Camel; pages on other topics are in [`deprecated/`](deprecated/README.md). Link to other pages with absolute paths that include the base and a trailing slash, such as `/lina/tools/cli/`.

The site teaches the Lina language only. `scripts/check-terms.mjs` fails when a page names one of the terms that `scripts/terms.mjs` keeps as hashes (`node --test scripts/terms.test.mjs` tests the guard).

### Runnable examples

Every complete script on a page is a test. Code blocks belong to an example when their meta string has `test="<id>"`. To share one input or module across two examples on the same page, give its fence both IDs, as in `test="report unit"`.

````md
```json title="orders.json" test="totals" input
{ "orders": [{ "id": 1, "total": 9.5 }] }
```

```lina test="totals"
output application/json
---
payload.orders map (order) -> order.total
```

```json title="Output" test="totals" output
[
  9.5
]
```
````

| Block | Meta |
| --- | --- |
| The script (one per example) | ` ```lina test="id" `, optionally `title="name.lina"`, `args="-p region=EU"` (more `lina run` arguments) or `cmd="unit"` / `cmd="check"` (run `lina unit` / `lina check` on it) |
| An input | ` ```json test="id" input ` (named `payload`) or `input="customers"`. A title of `title="customers.csv"` sets the file name, and with it the format |
| Another file, such as a module | ` ```lina test="id" file="lib/pricing.lina" ` |
| The expected standard output | ` ```json test="id" output ` |
| An expected failure | ` ```text test="id" error `: the run must fail and standard error must contain each line |
| An expected warning | ` ```text test="id" warning `: the run must succeed and standard error must contain each line |

`npm run test:examples` writes each example's files into a temporary directory and runs `lina run -f <script> -i <name>=<file>...`. Browser examples also get a "Try it in Studio" link with all inputs and files. Use the `cli` flag on a script fence if the example needs a host-only feature.

### Generated pages

`scripts/gen-reference.mjs` builds the following files from their sources.

| Page | Source |
| --- | --- |
| `reference/stdlib/*.md` | `docs/reference/stdlib.md`, itself generated from the builtin registry by `cargo run -p xtask -- stdlib-docs`. Each example is rewritten as a Lina script and run to record its output. |
| `reference/changelog.md` | `CHANGELOG.md` |
| `src/generated/formats.json` | `dataFormatsDescriptor()` of the binary |
| `src/generated/functions.json` | Standard library docs, signatures, runnable projects and the CLI results linked to each entry |

## Publish Maven artifacts

Staging downloads the JVM repository ZIP from the Lina GitHub release and the
plugin JAR and POM from the connector release. Add their SHA-256 digests to
[`stage-maven.mjs`](scripts/stage-maven.mjs) when publishing a release. Keep
previous entries so that builds pinned to older releases continue to resolve.
Staging requires `unzip`. It verifies each input and writes Maven checksum files
under `public/maven/de/ralsr/lina/`. Check the example apps with an isolated
Maven cache, using `-C` for strict checksum validation.
