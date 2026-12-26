#!/usr/bin/env node
// Reproducible 1-to-1 benchmark harness comparing Lina against DataWeave, jaq,
// VRL, Bloblang, Miller, jq, yq, JSONata, and xsltproc on deterministic datasets.
//
// With no arguments this refreshes the whole site snapshot. Use --mule-only to
// refresh just the warm flows on the same host, or pass an output path to run
// the CLIs separately. Use --with-mule for a full run at a custom path.

// From the repository root with Java 17 and the tools listed on the page:
//   node website/scripts/run-benchmarks.mjs --with-mule website/src/generated/benchmarks.json
//   node website/scripts/run-load-benchmarks.mjs website/src/generated/load-benchmarks.json
// Set MULE_CONNECTOR_DIR if the connector is outside ../mule-lina-connector.
// With Mule, the connector's bundled executable is also the measured CLI.
// To measure an override, set serveBinary in a copy of the benchmark XML to
// the absolute path of the lina executable on PATH.

import { benchmarkWorker, checksum } from "./benchmark-worker.mjs";
import { generateOrders, REGIONS, STATUSES } from "./benchmark-orders.mjs";
import { execFileSync, spawnSync } from "node:child_process";
import { cpSync, mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { cpus, tmpdir, totalmem } from "node:os";
import { delimiter, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const cliArgs = process.argv.slice(2);
const muleOnly = cliArgs.includes("--mule-only");
const outArg = cliArgs.find(a => !a.startsWith("--"));
const withMule = muleOnly || !outArg || cliArgs.includes("--with-mule");
const outPath = resolve(outArg ?? join(here, "../src/generated/benchmarks.json"));
const muleConnectorDir = resolve(process.env.MULE_CONNECTOR_DIR ?? join(here, "../../../mule-lina-connector"));
const jsonataModule = process.env.JSONATA_PATH ?? "/tmp/lina-bench-tools/node_modules/jsonata/jsonata.js";
const vectorBin = process.env.VECTOR_BIN ?? "/tmp/lina-bench-tools/vector/vector-arm64-apple-darwin/bin/vector";

const RUNS = Number(process.env.BENCH_RUNS ?? 5);
if (!Number.isSafeInteger(RUNS) || RUNS < 1 || RUNS % 2 === 0) throw new Error("BENCH_RUNS must be a positive odd integer");
const WARMUP = 1;

function versionLine(cmd, args) {
  try {
    return execFileSync(cmd, args, { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] }).trim();
  } catch (e) {
    return (e.stdout || e.stderr || "").toString().trim();
  }
}

function getHardware() {
  const cpu = versionLine("sysctl", ["-n", "machdep.cpu.brand_string"]) || cpus()[0]?.model || "unknown";
  const ramGb = Math.round(totalmem() / 1073741824);
  const osName = versionLine("sw_vers", ["-productName"]) || process.platform;
  const osVer = versionLine("sw_vers", ["-productVersion"]) || "";
  return {
    cpu,
    cores: cpus().length,
    ramGb,
    os: `${osName} ${osVer}`.trim(),
    arch: process.arch,
  };
}

function getEngineMeta() {
  const linaVer = versionLine("lina", ["--version"]).replace(/^lina\s+/, "");
  const dwRaw = versionLine("dw", ["--version"]);
  const dwCli = dwRaw.match(/Command Line\s*:\s*(\S+)/)?.[1] ?? "unknown";
  const dwRt = dwRaw.match(/Runtime\s*:\s*(\S+)/)?.[1] ?? "unknown";
  const jaqVer = versionLine("jaq", ["--version"]).replace(/^jaq\s+/, "");
  const vecVer = versionLine(vectorBin, ["--version"]).match(/vector\s+(\S+)/)?.[1] ?? "unknown";
  const benthosVer = versionLine("brew", ["list", "--versions", "benthos"]).split(/\s+/)[1] ?? "unknown";
  const mlrVer = versionLine("mlr", ["--version"]).replace(/^mlr\s+/, "");
  const jqVer = versionLine("jq", ["--version"]).replace(/^jq-/, "");
  const yqVer = versionLine("yq", ["--version"]).match(/v?(\d+\.\d+\.\d+)/)?.[1] ?? "unknown";
  const xsltRaw = versionLine("xsltproc", ["--version"]);
  const libxslt = xsltRaw.match(/libxslt\s+(\d+)/)?.[1] ?? "";
  const jsonataPkg = JSON.parse(readFileSync(join(dirname(jsonataModule), "package.json"), "utf8"));

  return [
    {
      id: "lina",
      name: "Lina",
      version: linaVer,
      sha256: checksum(execFileSync("which", ["lina"], { encoding: "utf8" }).trim()),
      runtime: "Rust native",
      formats: ["JSON", "XML", "CSV", "YAML", "NDJSON", "10+ more"],
      streaming: true,
      color: "#0c50a4",
      darkColor: "#58a6ff",
    },
    {
      id: "dataweave",
      name: "DataWeave",
      version: `CLI ${dwCli} (RT ${dwRt})`,
      runtime: "GraalVM native",
      formats: ["JSON", "XML", "CSV", "YAML", "more"],
      streaming: true,
      color: "#c27400",
      darkColor: "#f3b15c",
    },
    {
      id: "jaq",
      name: "jaq",
      version: jaqVer,
      runtime: "Rust native",
      formats: ["JSON"],
      streaming: false,
      color: "#d9468f",
      darkColor: "#f48bbd",
    },
    {
      id: "vrl",
      name: "VRL",
      version: `Vector ${vecVer}`,
      runtime: "Rust native",
      formats: ["JSON"],
      streaming: false,
      color: "#7a5238",
      darkColor: "#cfa78a",
    },
    {
      id: "bloblang",
      name: "Bloblang",
      version: `Benthos ${benthosVer}`,
      runtime: "Go native",
      formats: ["JSON", "CSV", "YAML"],
      streaming: true,
      color: "#0e8a9c",
      darkColor: "#5ed6e6",
    },
    {
      id: "miller",
      name: "Miller (mlr)",
      version: mlrVer,
      runtime: "Go native",
      formats: ["JSON", "CSV", "TSV", "NDJSON"],
      streaming: true,
      color: "#7a8c1e",
      darkColor: "#b8cf4a",
    },
    {
      id: "jq",
      name: "jq",
      version: jqVer,
      runtime: "C native",
      formats: ["JSON"],
      streaming: true,
      color: "#0d8a6a",
      darkColor: "#54d6ad",
    },
    {
      id: "yq",
      name: "yq",
      version: yqVer,
      runtime: "Go native",
      formats: ["JSON", "YAML", "XML", "CSV", "TOML"],
      streaming: false,
      color: "#8c52b8",
      darkColor: "#c594f2",
    },
    {
      id: "jsonata",
      name: "JSONata",
      version: `${jsonataPkg.version} (Node ${process.version.slice(1)})`,
      runtime: "JavaScript (V8)",
      formats: ["JSON"],
      streaming: false,
      color: "#c2452d",
      darkColor: "#ff8a70",
    },
    {
      id: "xsltproc",
      name: "XSLT (xsltproc)",
      version: `libxslt ${libxslt}`,
      runtime: "C native",
      formats: ["XML"],
      streaming: false,
      color: "#5b7285",
      darkColor: "#9ab3c7",
    },
  ];
}

// Deterministic generators (fixed seed math, zero randomness)
const TIERS = ["gold", "silver", "bronze", "enterprise"];

function generateCustomers(count) {
  const arr = new Array(count);
  for (let i = 0; i < count; i++) {
    arr[i] = {
      id: `C-${String(i).padStart(4, "0")}`,
      name: `Customer ${i}`,
      tier: TIERS[i % 4],
    };
  }
  return arr;
}

function writeCsv(path, rows) {
  const chunks = ["id,region,active,score,tier\n"];
  for (let i = 0; i < rows; i++) {
    const active = i % 3 !== 0 ? "true" : "false";
    const score = 40 + ((i * 37) % 61);
    chunks.push(`U-${String(i).padStart(6, "0")},${REGIONS[i % 4]},${active},${score},${TIERS[i % 4]}\n`);
  }
  writeFileSync(path, chunks.join(""));
}

function writeOrdersXml(path, count) {
  const chunks = ['<?xml version="1.0" encoding="UTF-8"?>\n<orders>\n'];
  for (let i = 0; i < count; i++) {
    const region = REGIONS[i % 4];
    const status = STATUSES[i % 4];
    const total = (15 + ((i * 737) % 48500) / 100).toFixed(2);
    const itemCount = (i % 3) + 1;
    let itemsXml = "";
    for (let j = 0; j < itemCount; j++) {
      const sku = `SKU-${String((i + j * 7) % 90).padStart(3, "0")}`;
      const qty = (j % 3) + 1;
      itemsXml += `<item sku="${sku}" qty="${qty}"/>`;
    }
    chunks.push(
      `  <order id="ORD-${String(i).padStart(6, "0")}" region="${region}" status="${status}"><total>${total}</total><items>${itemsXml}</items></order>\n`
    );
  }
  chunks.push("</orders>\n");
  writeFileSync(path, chunks.join(""));
}

// Measure exact child wall time and kernel peak RSS via os.wait4 (zero shell wrapper overhead).
const WAIT4_HELPER = `
import json, os, subprocess, sys, tempfile, time
req = json.loads(sys.stdin.read())
cmd = [req["cmd"], *req["args"]]
out_path = req["outPath"]
runs = req["runs"]
warmup = req["warmup"]

def run_one():
    with open(out_path, "wb") as out_f, open(os.devnull, "rb") as devnull, tempfile.TemporaryFile() as errors:
        t0 = time.perf_counter()
        p = subprocess.Popen(cmd, stdin=devnull, stdout=out_f, stderr=errors)
        _, status, ru = os.wait4(p.pid, 0)
        dt_ms = (time.perf_counter() - t0) * 1000.0
        p.returncode = rc = os.waitstatus_to_exitcode(status)
        if rc != 0:
            errors.seek(0)
            err = errors.read().decode("utf-8", errors="replace")
            sys.stderr.write(f"rc={rc}\\n{err}")
            sys.exit(1)
        rss_mib = (ru.ru_maxrss / 1048576.0) if sys.platform == "darwin" else (ru.ru_maxrss / 1024.0)
        return dt_ms, rss_mib

for _ in range(warmup):
    run_one()

times = []
max_rss = 0.0
for _ in range(runs):
    dt_ms, rss_mib = run_one()
    times.append(dt_ms)
    if rss_mib > max_rss:
        max_rss = rss_mib

print(json.dumps({"times": times, "maxRssMib": max_rss}))
`;

function benchmark(label, cmd, args, outPath, runs = RUNS) {
  const res = spawnSync("python3", ["-c", WAIT4_HELPER], {
    input: JSON.stringify({ cmd, args, outPath, runs, warmup: WARMUP }),
    encoding: "utf8",
    maxBuffer: 16 * 1024 * 1024,
  });
  if (res.status !== 0) {
    throw new Error(`${cmd} ${args.join(" ")} failed:\n${res.stderr}`);
  }
  const { times, maxRssMib } = JSON.parse(res.stdout);
  times.sort((a, b) => a - b);
  const median = times[Math.floor(times.length / 2)];
  const result = {
    medianMs: Number(median.toFixed(1)),
    minMs: Number(times[0].toFixed(1)),
    maxMs: Number(times[times.length - 1].toFixed(1)),
    rssMib: Number(maxRssMib.toFixed(1)),
    runs: times.map(t => Number(t.toFixed(1))),
  };
  console.log(`  ${label.padEnd(11)} median=${String(result.medianMs).padStart(7)} ms  min=${String(result.minMs).padStart(7)} ms  rss=${String(result.rssMib).padStart(6)} MiB`);
  return result;
}

// Semantic comparison helpers
function normalizeNumbers(val) {
  if (Array.isArray(val)) return val.map(normalizeNumbers);
  if (val && typeof val === "object") {
    const out = {};
    for (const k of Object.keys(val).sort()) out[k] = normalizeNumbers(val[k]);
    return out;
  }
  if (typeof val === "number") return Number(val.toFixed(4));
  return val;
}

function verifyJsonParity(refPath, testPath, engine) {
  const rawA = readFileSync(refPath, "utf8");
  const rawB = readFileSync(testPath, "utf8");
  let parsedA, parsedB;
  try { parsedA = JSON.parse(rawA); } catch (e) { throw new Error(`Reference JSON invalid (${refPath}): ${e.message}`); }
  try { parsedB = JSON.parse(rawB); } catch (e) { throw new Error(`Output JSON invalid for ${engine} (len=${rawB.length}): ${e.message}\n  head: ${rawB.slice(0, 200)}`); }
  const a = JSON.stringify(normalizeNumbers(parsedA));
  const b = JSON.stringify(normalizeNumbers(parsedB));
  if (a !== b) {
    throw new Error(`JSON parity mismatch for ${engine}:\n  ref : ${a.slice(0, 300)}\n  got : ${b.slice(0, 300)}`);
  }
}

function normalizeXml(text) {
  return text
    .replace(/<\?xml[^?]*\?>/g, "")
    .replace(/>\s+</g, "><")
    .trim();
}

function verifyXmlParity(refPath, testPath, engine) {
  const a = normalizeXml(readFileSync(refPath, "utf8"));
  const b = normalizeXml(readFileSync(testPath, "utf8"));
  if (a !== b) {
    throw new Error(`XML parity mismatch for ${engine}:\n  ref : ${a.slice(0, 300)}\n  got : ${b.slice(0, 300)}`);
  }
}

const work = mkdtempSync(join(tmpdir(), "lina-bench-"));
console.log("Working directory:", work);

function run() {
  const xml = withMule ? readFileSync(join(muleConnectorDir, "src/test/resources/bench-mule-config.xml"), "utf8") : null;
  const worker = withMule ? benchmarkWorker(muleConnectorDir, xml, work) : null;
  if (worker?.bundled) process.env.PATH = work + delimiter + process.env.PATH;

  // Prepare Node JSONata runner wrapper
  const jsonataRunner = join(work, "run-jsonata.mjs");
  writeFileSync(
    jsonataRunner,
    `import { readFileSync } from "node:fs";
import { createRequire } from "node:module";
const require = createRequire(import.meta.url);
const jsonata = require(${JSON.stringify(jsonataModule)});
const exprSrc = readFileSync(process.argv[2], "utf8");
const data = JSON.parse(readFileSync(process.argv[3], "utf8"));
const bindings = {};
for (let i = 4; i < process.argv.length; i++) {
  const eq = process.argv[i].indexOf("=");
  const key = process.argv[i].slice(0, eq);
  const file = process.argv[i].slice(eq + 1);
  bindings[key] = JSON.parse(readFileSync(file, "utf8"));
}
const expr = jsonata(exprSrc);
const result = await expr.evaluate(data, bindings);
process.stdout.write(JSON.stringify(result));
`
  );

  // Generate shared datasets (newline-terminated so line-oriented CLIs like blobl/vrl read the exact same file)
  const tinyJson = join(work, "tiny.json");
  writeFileSync(tinyJson, '{"ok":true}\n');
  const tinyXml = join(work, "tiny.xml");
  writeFileSync(tinyXml, '<?xml version="1.0" encoding="UTF-8"?><ok>true</ok>\n');

  const orders25kPath = join(work, "orders-25k.json");
  writeFileSync(orders25kPath, JSON.stringify(generateOrders(25000)) + "\n");
  const orders25kMib = Number((statSync(orders25kPath).size / 1048576).toFixed(2));

  const orders50kPath = join(work, "orders-50k.json");
  writeFileSync(orders50kPath, JSON.stringify(generateOrders(50000)) + "\n");
  const orders50kMib = Number((statSync(orders50kPath).size / 1048576).toFixed(2));

  const customersPath = join(work, "customers.json");
  writeFileSync(customersPath, JSON.stringify(generateCustomers(2000)) + "\n");
  const customersMib = Number((statSync(customersPath).size / 1048576).toFixed(2));

  const csvPath = join(work, "users-100k.csv");
  writeCsv(csvPath, 100000);
  const csvMib = Number((statSync(csvPath).size / 1048576).toFixed(2));

  const xmlPath = join(work, "orders-25k.xml");
  writeOrdersXml(xmlPath, 25000);
  const xmlMib = Number((statSync(xmlPath).size / 1048576).toFixed(2));

  const streamOrders = 250000;
  const streamJsonPath = join(work, "orders-250k.json");
  writeFileSync(streamJsonPath, JSON.stringify(generateOrders(streamOrders)) + "\n");
  const streamLinesPath = join(work, "orders-250k.ndjson");
  writeFileSync(streamLinesPath, generateOrders(streamOrders).map(order => JSON.stringify(order) + "\n").join(""));
  const streamJsonMib = Number((statSync(streamJsonPath).size / 1048576).toFixed(2));

  console.log(`Datasets: orders25k=${orders25kMib} MiB, orders50k=${orders50kMib} MiB, customers=${customersMib} MiB, csv100k=${csvMib} MiB, xml25k=${xmlMib} MiB, stream250k=${streamJsonMib} MiB`);

  const scriptFile = (name, content) => {
    const p = join(work, name);
    writeFileSync(p, content);
    return p;
  };

  const scalePaths = new Map([
    [5000, join(work, "orders-5000.json")], [25000, orders25kPath],
    [50000, orders50kPath], [100000, join(work, "orders-100000.json")],
  ]);
  for (const count of [5000, 100000]) {
    writeFileSync(scalePaths.get(count), JSON.stringify(generateOrders(count)) + "\n");
  }
  if (muleOnly) {
    const snapshot = JSON.parse(readFileSync(outPath, "utf8"));
    if (JSON.stringify(snapshot.hardware) !== JSON.stringify(getHardware())) {
      throw new Error("Run the full benchmark suite when changing hardware");
    }
    return measureMule(snapshot, xml, worker);
  }

  const workloads = [];

  // ---------------------------------------------------------------------------
  // 1. Cold CLI Startup (all 10 engines)
  // ---------------------------------------------------------------------------
  {
    console.log("\n[1/10] Cold CLI startup");
    const scripts = {
      lina: `%lina 0.1\noutput application/json indent=false\n---\npayload`,
      dataweave: `%dw 2.0\noutput application/json indent=false\n---\npayload`,
      jaq: `.`,
      vrl: `.`,
      bloblang: `root = this`,
      miller: `mlr --ijson --ojson --no-jlistwrap cat tiny.json`,
      jq: `.`,
      yq: `.`,
      jsonata: `$`,
      xsltproc: `<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">\n  <xsl:template match="/"><xsl:copy-of select="."/></xsl:template>\n</xsl:stylesheet>`,
    };
    const fLina = scriptFile("startup.lina", scripts.lina);
    const fDw = scriptFile("startup.dwl", scripts.dataweave);
    const fVrl = scriptFile("startup.vrl", scripts.vrl);
    const fBlobl = scriptFile("startup.blobl", scripts.bloblang);
    const fJsn = scriptFile("startup.jsonata", scripts.jsonata);
    const fXsl = scriptFile("startup.xsl", scripts.xsltproc);

    const results = {};
    const out = (e) => join(work, `out-startup-${e}`);
    results.lina = benchmark("lina", "lina", ["run", "-f", fLina, "-i", `payload=${tinyJson}`], out("lina"));
    results.dataweave = benchmark("dataweave", "dw", ["run", "-f", fDw, "-i", `payload=${tinyJson}`], out("dw"));
    results.jaq = benchmark("jaq", "jaq", ["-c", scripts.jaq, tinyJson], out("jaq"));
    results.vrl = benchmark("vrl", vectorBin, ["vrl", "--input", tinyJson, "--program", fVrl], out("vrl"));
    results.bloblang = benchmark("bloblang", "benthos", ["blobl", "-i", tinyJson, "-f", fBlobl], out("bloblang"));
    results.miller = benchmark("miller", "mlr", ["--ijson", "--ojson", "--no-jlistwrap", "cat", tinyJson], out("miller"));
    results.jq = benchmark("jq", "jq", ["-c", scripts.jq, tinyJson], out("jq"));
    results.yq = benchmark("yq", "yq", ["-o=json", "-I=0", scripts.yq, tinyJson], out("yq"));
    results.jsonata = benchmark("jsonata", "node", [jsonataRunner, fJsn, tinyJson], out("jsonata"));
    results.xsltproc = benchmark("xsltproc", "xsltproc", [fXsl, tinyXml], out("xsltproc"));
    verifyXmlParity(tinyXml, out("xsltproc"), "xsltproc");

    for (const e of ["dw", "jaq", "vrl", "bloblang", "miller", "jq", "yq", "jsonata"]) verifyJsonParity(out("lina"), out(e), e);

    workloads.push({
      id: "startup",
      name: "Cold CLI startup",
      category: "Startup",
      inputFormat: "JSON / XML",
      outputFormat: "JSON / XML",
      inputMib: 0.0,
      inputLabel: "11 B",
      description: "Process spawn, script parse, and identity serialization on a 1-line document across all 10 engines.",
      scripts,
      results,
    });
  }

  // ---------------------------------------------------------------------------
  // 2. JSON Filter & Reshape (50k orders ~8.5 MiB) — 9-way!
  // ---------------------------------------------------------------------------
  {
    console.log("\n[2/10] JSON filter & reshape (50,000 orders)");
    const scripts = {
      lina: `%lina 0.1
output application/json indent=false
---
(payload filter (o) -> o.status == "paid" && o.total >= 100)
  map (o) -> {
    id: o.id,
    region: o.region,
    total: o.total,
    itemCount: sizeOf(o.items)
  }`,
      dataweave: `%dw 2.0
output application/json indent=false
---
(payload filter (o) -> o.status == "paid" and o.total >= 100)
  map (o) -> {
    id: o.id,
    region: o.region,
    total: o.total,
    itemCount: sizeOf(o.items)
  }`,
      jaq: `[.[] | select(.status == "paid" and .total >= 100) | {id, region, total, itemCount: (.items | length)}]`,
      vrl: `arr = array!(.)
filtered = filter(arr) -> |_i, o| { string!(o.status) == "paid" && to_float!(o.total) >= 100.0 }
map_values(filtered) -> |o| {
  { "id": o.id, "region": o.region, "total": o.total, "itemCount": length!(o.items) }
}`,
      bloblang: `root = this.filter(o -> o.status == "paid" && o.total >= 100).map_each(o -> {
  "id": o.id,
  "region": o.region,
  "total": o.total,
  "itemCount": o.items.length()
})`,
      miller: `mlr --ijson --ojson \\
  filter '$status == "paid" && $total >= 100' \\
  then put '$itemCount = length($items)' \\
  then cut -f id,region,total,itemCount orders.json`,
      jq: `[.[] | select(.status == "paid" and .total >= 100) | {id, region, total, itemCount: (.items | length)}]`,
      yq: `[.[] | select(.status == "paid" and .total >= 100) | {"id": .id, "region": .region, "total": .total, "itemCount": (.items | length)}]`,
      jsonata: `$[status = "paid" and total >= 100].{"id": id, "region": region, "total": total, "itemCount": $count(items)}`,
    };
    const fLina = scriptFile("filter.lina", scripts.lina);
    const fDw = scriptFile("filter.dwl", scripts.dataweave);
    const fVrl = scriptFile("filter.vrl", scripts.vrl);
    const fBlobl = scriptFile("filter.blobl", scripts.bloblang);
    const fJsn = scriptFile("filter.jsonata", scripts.jsonata);
    const out = (e) => join(work, `out-filter-${e}.json`);

    const results = {};
    results.lina = benchmark("lina", "lina", ["run", "-f", fLina, "-i", `payload=${orders50kPath}`], out("lina"));
    results.dataweave = benchmark("dataweave", "dw", ["run", "-f", fDw, "-i", `payload=${orders50kPath}`], out("dw"));
    results.jaq = benchmark("jaq", "jaq", ["-c", scripts.jaq, orders50kPath], out("jaq"));
    results.vrl = benchmark("vrl", vectorBin, ["vrl", "--input", orders50kPath, "--program", fVrl], out("vrl"));
    results.bloblang = benchmark("bloblang", "benthos", ["blobl", "--max-token-length", "30000000", "-i", orders50kPath, "-f", fBlobl], out("bloblang"));
    results.miller = benchmark("miller", "mlr", ["--ijson", "--ojson", "filter", '$status == "paid" && $total >= 100', "then", "put", "$itemCount = length($items)", "then", "cut", "-f", "id,region,total,itemCount", orders50kPath], out("miller"));
    results.jq = benchmark("jq", "jq", ["-c", scripts.jq, orders50kPath], out("jq"));
    results.yq = benchmark("yq", "yq", ["-o=json", "-I=0", scripts.yq, orders50kPath], out("yq"));
    results.jsonata = benchmark("jsonata", "node", [jsonataRunner, fJsn, orders50kPath], out("jsonata"));

    for (const e of ["dw", "jaq", "vrl", "bloblang", "miller", "jq", "yq", "jsonata"]) verifyJsonParity(out("lina"), out(e), e);

    workloads.push({
      id: "json-filter",
      name: "JSON filter & reshape",
      category: "JSON",
      inputFormat: "JSON",
      outputFormat: "JSON",
      inputMib: orders50kMib,
      inputLabel: `50k orders (${orders50kMib} MiB)`,
      description: "Filter 50,000 nested order records by status and total, then project each match into a smaller summary object with item count.",
      scripts,
      results,
    });
  }

  // ---------------------------------------------------------------------------
  // 3. JSON Group & Aggregate (50k orders ~8.5 MiB) — 8-way!
  // ---------------------------------------------------------------------------
  {
    console.log("\n[3/10] JSON groupBy & aggregate (50,000 orders)");
    const scripts = {
      lina: `%lina 0.1
output application/json indent=false
---
(payload groupBy (o) -> o.region)
  mapObject (orders, region) -> {
    (region): {
      orders: sizeOf(orders),
      revenue: sum(orders map (o) -> o.total)
    }
  }`,
      dataweave: `%dw 2.0
output application/json indent=false
---
(payload groupBy (o) -> o.region)
  mapObject (orders, region) -> {
    (region): {
      orders: sizeOf(orders),
      revenue: sum(orders map (o) -> o.total)
    }
  }`,
      jaq: `group_by(.region) | map({key: .[0].region, value: {orders: length, revenue: (map(.total) | add)}}) | from_entries`,
      vrl: `acc = {}
for_each(array!(.)) -> |_i, o| {
  r = string!(o.region)
  prev, _ = get(acc, [r])
  if prev == null {
    acc = set!(acc, [r], { "orders": 1, "revenue": to_float!(o.total) })
  } else {
    acc = set!(acc, [r], { "orders": int!(prev.orders) + 1, "revenue": to_float!(prev.revenue) + to_float!(o.total) })
  }
}
acc`,
      bloblang: `root = this.fold({}, item -> item.tally.assign({
  item.value.region: {
    "orders": item.tally.get(item.value.region).orders.or(0) + 1,
    "revenue": item.tally.get(item.value.region).revenue.or(0) + item.value.total
  }
}))`,
      jq: `group_by(.region) | map({key: .[0].region, value: {orders: length, revenue: (map(.total) | add)}}) | from_entries`,
      yq: `group_by(.region) | map({.[0].region: {"orders": length, "revenue": ([.[].total] | .[] as $x ireduce (0; . + $x))}}) | .[] as $i ireduce ({}; . * $i)`,
      jsonata: `$ { region: { "orders": $count($), "revenue": $sum(total) } }`,
    };

    const fLina = scriptFile("group.lina", scripts.lina);
    const fDw = scriptFile("group.dwl", scripts.dataweave);
    const fVrl = scriptFile("group.vrl", scripts.vrl);
    const fBlobl = scriptFile("group.blobl", scripts.bloblang);
    const fJsn = scriptFile("group.jsonata", scripts.jsonata);
    const out = (e) => join(work, `out-group-${e}.json`);

    const results = {};
    results.lina = benchmark("lina", "lina", ["run", "-f", fLina, "-i", `payload=${orders50kPath}`], out("lina"));
    results.dataweave = benchmark("dataweave", "dw", ["run", "-f", fDw, "-i", `payload=${orders50kPath}`], out("dw"));
    results.jaq = benchmark("jaq", "jaq", ["-c", scripts.jaq, orders50kPath], out("jaq"));
    results.vrl = benchmark("vrl", vectorBin, ["vrl", "--input", orders50kPath, "--program", fVrl], out("vrl"));
    results.bloblang = benchmark("bloblang", "benthos", ["blobl", "--max-token-length", "30000000", "-i", orders50kPath, "-f", fBlobl], out("bloblang"));
    results.jq = benchmark("jq", "jq", ["-c", scripts.jq, orders50kPath], out("jq"));
    results.yq = benchmark("yq", "yq", ["-o=json", "-I=0", scripts.yq, orders50kPath], out("yq"));
    results.jsonata = benchmark("jsonata", "node", [jsonataRunner, fJsn, orders50kPath], out("jsonata"));

    for (const e of ["dw", "jaq", "vrl", "bloblang", "jq", "yq", "jsonata"]) verifyJsonParity(out("lina"), out(e), e);

    workloads.push({
      id: "json-groupby",
      name: "JSON groupBy & aggregate",
      category: "JSON",
      inputFormat: "JSON",
      outputFormat: "JSON",
      inputMib: orders50kMib,
      inputLabel: `50k orders (${orders50kMib} MiB)`,
      description: "Group all 50,000 orders by region into a keyed summary object with per-region order count and total revenue.",
      scripts,
      results,
    });
  }

  // ---------------------------------------------------------------------------
  // 4. JSON Sort & Top 100 (25k orders ~4.2 MiB) — 8-way!
  // ---------------------------------------------------------------------------
  {
    console.log(`\n[4/10] JSON sort & top 100 (25,000 orders, ${orders25kMib} MiB)`);
    const scripts = {
      lina: `%lina 0.1
output application/json indent=false
---
((payload map (o) -> { id: o.id, region: o.region, total: o.total })
  orderBy (o) -> -o.total)[0 to 99]`,
      dataweave: `%dw 2.0
output application/json indent=false
---
((payload map (o) -> { id: o.id, region: o.region, total: o.total })
  orderBy (o) -> -o.total)[0 to 99]`,
      jaq: `[sort_by(-.total)[:100][] | {id, region, total}]`,
      bloblang: `root = this.sort_by(o -> -o.total).slice(0, 100).map_each(o -> {
  "id": o.id,
  "region": o.region,
  "total": o.total
})`,
      miller: `mlr --ijson --ojson \\
  sort -nr total \\
  then head -n 100 \\
  then cut -f id,region,total orders.json`,
      jq: `[sort_by(-.total)[:100][] | {id, region, total}]`,
      yq: `sort_by(.total) | reverse | .[0:100] | [.[] | {"id": .id, "region": .region, "total": .total}]`,
      jsonata: `($^(>total))[[0..99]].{"id": id, "region": region, "total": total}`,
    };

    const fLina = scriptFile("sort.lina", scripts.lina);
    const fDw = scriptFile("sort.dwl", scripts.dataweave);
    const fBlobl = scriptFile("sort.blobl", scripts.bloblang);
    const fJsn = scriptFile("sort.jsonata", scripts.jsonata);
    const out = (e) => join(work, `out-sort-${e}.json`);

    const results = {};
    results.lina = benchmark("lina", "lina", ["run", "-f", fLina, "-i", `payload=${orders25kPath}`], out("lina"));
    results.dataweave = benchmark("dataweave", "dw", ["run", "-f", fDw, "-i", `payload=${orders25kPath}`], out("dw"), 3);
    results.jaq = benchmark("jaq", "jaq", ["-c", scripts.jaq, orders25kPath], out("jaq"));
    results.bloblang = benchmark("bloblang", "benthos", ["blobl", "--max-token-length", "30000000", "-i", orders25kPath, "-f", fBlobl], out("bloblang"));
    results.miller = benchmark("miller", "mlr", ["--ijson", "--ojson", "sort", "-nr", "total", "then", "head", "-n", "100", "then", "cut", "-f", "id,region,total", orders25kPath], out("miller"));
    results.jq = benchmark("jq", "jq", ["-c", scripts.jq, orders25kPath], out("jq"));
    results.yq = benchmark("yq", "yq", ["-o=json", "-I=0", scripts.yq, orders25kPath], out("yq"));
    results.jsonata = benchmark("jsonata", "node", [jsonataRunner, fJsn, orders25kPath], out("jsonata"));

    for (const e of ["dw", "jaq", "bloblang", "miller", "jq", "yq", "jsonata"]) verifyJsonParity(out("lina"), out(e), e);

    workloads.push({
      id: "json-sort",
      name: "JSON sort & top 100",
      category: "JSON",
      inputFormat: "JSON",
      outputFormat: "JSON",
      inputMib: orders25kMib,
      inputLabel: `25k orders (${orders25kMib} MiB)`,
      description: "Sort 25,000 orders by descending total, slice the top 100, and project id, region, and total.",
      scripts,
      results,
    });
  }

  // ---------------------------------------------------------------------------
  // 5. Multi-Input Join / Enrichment (25k orders + 2k customers) — 7-way!
  // ---------------------------------------------------------------------------
  {
    console.log("\n[5/10] Multi-input join / enrichment (25k orders + 2k customers)");
    const scripts = {
      lina: `%lina 0.1
output application/json indent=false
var byId = { (customers map (c) -> { (c.id): c }) }
---
payload map (o) -> do {
  var c = byId[o.customerId]
  ---
  { id: o.id, customer: c.name, tier: c.tier, total: o.total }
}`,
      dataweave: `%dw 2.0
output application/json indent=false
var byId = { (customers map (c) -> (c.id): c) }
---
payload map (o) -> do {
  var c = byId[o.customerId]
  ---
  { id: o.id, customer: c.name, tier: c.tier, total: o.total }
}`,
      jaq: `($customers[0] | map({key: .id, value: .}) | from_entries) as $byId | [.[] | $byId[.customerId] as $c | {id, customer: $c.name, tier: $c.tier, total}]`,
      miller: `mlr --ijson --ojson \\
  join -u -j customerId -l id -r customerId --lp cust_ -f customers.json \\
  then rename cust_name,customer,cust_tier,tier \\
  then cut -f id,customer,tier,total orders.json`,
      jq: `($customers[0] | map({key: .id, value: .}) | from_entries) as $byId | [.[] | $byId[.customerId] as $c | {id, customer: $c.name, tier: $c.tier, total}]`,
      yq: `select(fi == 1) as $cust | ($cust | map({.id: .}) | .[] as $i ireduce ({}; . * $i)) as $byId | select(fi == 0) | [.[] | . as $o | $byId[$o.customerId] as $c | {"id": $o.id, "customer": $c.name, "tier": $c.tier, "total": $o.total}]`,
      jsonata: `(\n  $byId := $customers { id: $ };\n  $.{"id": id, "customer": $lookup($byId, customerId).name, "tier": $lookup($byId, customerId).tier, "total": total}\n)`,
    };

    const fLina = scriptFile("join.lina", scripts.lina);
    const fDw = scriptFile("join.dwl", scripts.dataweave);
    const fJsn = scriptFile("join.jsonata", scripts.jsonata);
    const out = (e) => join(work, `out-join-${e}.json`);

    const results = {};
    results.lina = benchmark("lina", "lina", ["run", "-f", fLina, "-i", `payload=${orders25kPath}`, "-i", `customers=${customersPath}`], out("lina"));
    results.dataweave = benchmark("dataweave", "dw", ["run", "-f", fDw, "-i", `payload=${orders25kPath}`, "-i", `customers=${customersPath}`], out("dw"));
    results.jaq = benchmark("jaq", "jaq", ["-c", "--slurpfile", "customers", customersPath, scripts.jaq, orders25kPath], out("jaq"));
    results.miller = benchmark("miller", "mlr", ["--ijson", "--ojson", "join", "-u", "-j", "customerId", "-l", "id", "-r", "customerId", "--lp", "cust_", "-f", customersPath, "then", "rename", "cust_name,customer,cust_tier,tier", "then", "cut", "-f", "id,customer,tier,total", orders25kPath], out("miller"));
    results.jq = benchmark("jq", "jq", ["-c", "--slurpfile", "customers", customersPath, scripts.jq, orders25kPath], out("jq"));
    results.yq = benchmark("yq", "yq", ["eval-all", "-o=json", "-I=0", scripts.yq, orders25kPath, customersPath], out("yq"), 3);
    results.jsonata = benchmark("jsonata", "node", [jsonataRunner, fJsn, orders25kPath, `customers=${customersPath}`], out("jsonata"));

    for (const e of ["dw", "jaq", "miller", "jq", "yq", "jsonata"]) verifyJsonParity(out("lina"), out(e), e);

    workloads.push({
      id: "json-join",
      name: "Multi-input join",
      category: "JSON",
      inputFormat: "2× JSON",
      outputFormat: "JSON",
      inputMib: Number((orders25kMib + customersMib).toFixed(2)),
      inputLabel: `25k orders + 2k customers (${(orders25kMib + customersMib).toFixed(1)} MiB)`,
      description: "Index a 2,000-customer lookup file by ID and enrich all 25,000 orders with customer name and tier.",
      scripts,
      results,
    });
  }

  // ---------------------------------------------------------------------------
  // 6. CSV -> JSON Transform (100k rows ~2.8 MiB) — 4-way!
  // ---------------------------------------------------------------------------
  {
    console.log("\n[6/10] CSV -> JSON transform (100,000 rows)");
    const scripts = {
      lina: `%lina 0.1
input payload application/csv streaming=true
output application/json indent=false
---
(payload filter (r) -> r.active == "true" && (r.score as Number) >= 80)
  map (r) -> { id: r.id, region: r.region, score: r.score as Number }`,
      dataweave: `%dw 2.0
input payload application/csv streaming=true
output application/json indent=false
---
(payload filter (r) -> r.active == "true" and (r.score as Number) >= 80)
  map (r) -> { id: r.id, region: r.region, score: r.score as Number }`,
      miller: `mlr --icsv --ojson \\
  filter '$active == "true" && int($score) >= 80' \\
  then put '$score = int($score)' \\
  then cut -f id,region,score users.csv`,
      yq: `[.[] | select(.active == true and .score >= 80) | {"id": .id, "region": .region, "score": .score}]`,
    };
    const fLina = scriptFile("csv.lina", scripts.lina);
    const fDw = scriptFile("csv.dwl", scripts.dataweave);
    const out = (e) => join(work, `out-csv-${e}.json`);

    const results = {};
    results.lina = benchmark("lina", "lina", ["run", "-f", fLina, "-i", `payload=${csvPath}`], out("lina"));
    results.dataweave = benchmark("dataweave", "dw", ["run", "-f", fDw, "-i", `payload=${csvPath}`], out("dw"));
    results.miller = benchmark("miller", "mlr", ["--icsv", "--ojson", "filter", '$active == "true" && int($score) >= 80', "then", "put", "$score = int($score)", "then", "cut", "-f", "id,region,score", csvPath], out("miller"));
    results.yq = benchmark("yq", "yq", ["-p=csv", "-o=json", "-I=0", scripts.yq, csvPath], out("yq"));

    for (const e of ["dw", "miller", "yq"]) verifyJsonParity(out("lina"), out(e), e);

    workloads.push({
      id: "csv-to-json",
      name: "CSV to JSON",
      category: "Multi-format",
      inputFormat: "CSV",
      outputFormat: "JSON",
      inputMib: csvMib,
      inputLabel: `100k rows (${csvMib} MiB)`,
      description: "Read 100,000 CSV rows and write active users scoring at least 80 to compact JSON. Lina and DataWeave both use their streaming CSV readers.",
      scripts,
      results,
    });
  }

  // ---------------------------------------------------------------------------
  // 7. XML -> JSON Transform (25k orders ~3.7 MiB) — 3-way
  // ---------------------------------------------------------------------------
  {
    console.log("\n[7/10] XML -> JSON transform (25,000 XML orders)");
    const scripts = {
      lina: `%lina 0.1
output application/json indent=false
---
(payload.orders.*order filter (o) -> o.@status == "paid")
  map (o) -> {
    id: o.@id,
    region: o.@region,
    total: o.total as Number,
    itemCount: sizeOf(o.items.*item)
  }`,
      dataweave: `%dw 2.0
output application/json indent=false
---
(payload.orders.*order filter (o) -> o.@status == "paid")
  map (o) -> {
    id: o.@id,
    region: o.@region,
    total: o.total as Number,
    itemCount: sizeOf(o.items.*item)
  }`,
      yq: `[.orders.order[] | select(.["+@status"] == "paid") | {"id": .["+@id"], "region": .["+@region"], "total": (.total | tonumber), "itemCount": ((.items.item | (select(kind == "seq") // [.])) | length)}]`,
    };
    const fLina = scriptFile("xml2json.lina", scripts.lina);
    const fDw = scriptFile("xml2json.dwl", scripts.dataweave);
    const out = (e) => join(work, `out-xml2json-${e}.json`);

    const results = {};
    results.lina = benchmark("lina", "lina", ["run", "-f", fLina, "-i", `payload=${xmlPath}`], out("lina"));
    results.dataweave = benchmark("dataweave", "dw", ["run", "-f", fDw, "-i", `payload=${xmlPath}`], out("dw"));
    results.yq = benchmark("yq", "yq", ["-p=xml", "-o=json", "-I=0", scripts.yq, xmlPath], out("yq"));

    for (const e of ["dw", "yq"]) verifyJsonParity(out("lina"), out(e), e);

    workloads.push({
      id: "xml-to-json",
      name: "XML to JSON",
      category: "Multi-format",
      inputFormat: "XML",
      outputFormat: "JSON",
      inputMib: xmlMib,
      inputLabel: `25k orders (${xmlMib} MiB)`,
      description: "Parse XML elements with attributes and nested child lists, filter paid orders, convert totals to numbers, and emit JSON.",
      scripts,
      results,
    });
  }

  // ---------------------------------------------------------------------------
  // 8. XML -> XML Reshape (25k XML orders, 4-way with xsltproc!)
  // ---------------------------------------------------------------------------
  {
    console.log("\n[8/10] XML -> XML reshape (25,000 XML orders)");
    const scripts = {
      lina: `%lina 0.1
output application/xml indent=false
---
{
  summary: {
    ((payload.orders.*order filter (o) -> o.@status == "paid")
      map (o) -> {
        order @(id: o.@id, region: o.@region): {
          total: o.total,
          itemCount: sizeOf(o.items.*item)
        }
      })
  }
}`,
      dataweave: `%dw 2.0
output application/xml indent=false
---
summary: {
  ((payload.orders.*order filter (o) -> o.@status == "paid")
    map (o) -> {
      order @(id: o.@id, region: o.@region): {
        total: o.total,
        itemCount: sizeOf(o.items.*item)
      }
    })
}`,
      yq: `{"summary": {"order": [.orders.order[] | select(.["+@status"] == "paid") | {"+@id": .["+@id"], "+@region": .["+@region"], "total": .total, "itemCount": ((.items.item | (select(kind == "seq") // [.])) | length)}]}}`,
      xsltproc: `<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">
  <xsl:output method="xml" indent="no"/>
  <xsl:template match="/orders">
    <summary>
      <xsl:for-each select="order[@status='paid']">
        <order id="{@id}" region="{@region}">
          <total><xsl:value-of select="total"/></total>
          <itemCount><xsl:value-of select="count(items/item)"/></itemCount>
        </order>
      </xsl:for-each>
    </summary>
  </xsl:template>
</xsl:stylesheet>`,
    };
    const fLina = scriptFile("xml2xml.lina", scripts.lina);
    const fDw = scriptFile("xml2xml.dwl", scripts.dataweave);
    const fXsl = scriptFile("xml2xml.xsl", scripts.xsltproc);
    const out = (e) => join(work, `out-xml2xml-${e}.xml`);

    const results = {};
    results.lina = benchmark("lina", "lina", ["run", "-f", fLina, "-i", `payload=${xmlPath}`], out("lina"));
    results.dataweave = benchmark("dataweave", "dw", ["run", "-f", fDw, "-i", `payload=${xmlPath}`], out("dw"));
    results.yq = benchmark("yq", "yq", ["-p=xml", "-o=xml", "-I=0", scripts.yq, xmlPath], out("yq"));
    results.xsltproc = benchmark("xsltproc", "xsltproc", [fXsl, xmlPath], out("xsltproc"));

    for (const e of ["dw", "yq", "xsltproc"]) verifyXmlParity(out("lina"), out(e), e);

    workloads.push({
      id: "xml-to-xml",
      name: "XML to XML reshape",
      category: "Multi-format",
      inputFormat: "XML",
      outputFormat: "XML",
      inputMib: xmlMib,
      inputLabel: `25k orders (${xmlMib} MiB)`,
      description: "Filter paid XML orders and reshape attributes and child elements into a compact XML summary.",
      scripts,
      results,
    });
  }

  // ---------------------------------------------------------------------------
  // 9. Large JSON Streaming (250k orders ~42 MiB) — 5-way Time & Peak RSS!
  // ---------------------------------------------------------------------------
  {
    console.log(`\n[9/10] Large JSON array (250,000 orders, ${streamJsonMib} MiB)`);
    const scripts = {
      lina: `%lina 0.1
input payload application/json streaming=true
output application/json indent=false
---
(payload filter (o) -> o.status == "paid" && o.total >= 100)
  map (o) -> { id: o.id, region: o.region, total: o.total }`,
      dataweave: `%dw 2.0
input payload application/json streaming=true
output application/json indent=false
---
(payload filter (o) -> o.status == "paid" and o.total >= 100)
  map (o) -> { id: o.id, region: o.region, total: o.total }`,
      miller: `mlr --ijson --ojson \\
  filter '$status == "paid" && $total >= 100' \\
  then cut -f id,region,total orders.json`,
      jaq: `[.[] | select(.status == "paid" and .total >= 100) | {id, region, total}]`,
      jq: `[.[] | select(.status == "paid" and .total >= 100) | {id, region, total}]`,
    };
    const fLina = scriptFile("stream.lina", scripts.lina);
    const fDw = scriptFile("stream.dwl", scripts.dataweave);
    const out = (e) => join(work, `out-stream-${e}.json`);

    const results = {};
    results.lina = benchmark("lina", "lina", ["run", "--stream", "-f", fLina, "-i", `payload=${streamJsonPath}`], out("lina"), 3);
    results.dataweave = benchmark("dataweave", "dw", ["run", "-f", fDw, "-i", `payload=${streamJsonPath}`], out("dw"), 3);
    results.miller = benchmark("miller", "mlr", ["--ijson", "--ojson", "filter", '$status == "paid" && $total >= 100', "then", "cut", "-f", "id,region,total", streamJsonPath], out("miller"), 3);
    results.jaq = benchmark("jaq", "jaq", ["-c", scripts.jaq, streamJsonPath], out("jaq"), 3);
    results.jq = benchmark("jq", "jq", ["-c", scripts.jq, streamJsonPath], out("jq"), 3);

    for (const e of ["dw", "miller", "jaq", "jq"]) verifyJsonParity(out("lina"), out(e), e);

    workloads.push({
      id: "json-stream",
      name: "Large JSON array",
      category: "Streaming",
      inputFormat: "JSON",
      outputFormat: "JSON",
      inputMib: streamJsonMib,
      rows: streamOrders,
      inputLabel: `250k orders (${streamJsonMib} MiB)`,
      description: "Filter a JSON array of 250,000 orders and return the ID, region and total for each paid order with a total of at least 100. Lina and DataWeave stream the array. jaq, jq and Miller load it first.",
      scripts,
      results,
    });
  }

  // ---------------------------------------------------------------------------
  // 10. The same orders with one record per line, which every tool here streams.
  // The DataWeave CLI has no NDJSON format.
  // ---------------------------------------------------------------------------
  {
    console.log(`\n[10/10] NDJSON (250,000 orders, ${streamJsonMib} MiB)`);
    const filter = `select(.status == "paid" and .total >= 100) | {id, region, total}`;
    const scripts = {
      lina: `%lina 0.1
input payload application/x-ndjson streaming=true
output application/x-ndjson
---
(payload filter (o) -> o.status == "paid" && o.total >= 100)
  map (o) -> { id: o.id, region: o.region, total: o.total }`,
      miller: `mlr --ijsonl --ojsonl \\
  filter '$status == "paid" && $total >= 100' \\
  then cut -f id,region,total orders.ndjson`,
      jaq: filter,
      jq: filter,
    };
    const fLina = scriptFile("stream-lines.lina", scripts.lina);
    const out = (e) => join(work, `out-stream-lines-${e}.ndjson`);

    const results = {};
    results.lina = benchmark("lina", "lina", ["run", "--stream", "-f", fLina, "-i", `payload=${streamLinesPath}`], out("lina"));
    results.miller = benchmark("miller", "mlr", ["--ijsonl", "--ojsonl", "filter", '$status == "paid" && $total >= 100', "then", "cut", "-f", "id,region,total", streamLinesPath], out("miller"));
    results.jaq = benchmark("jaq", "jaq", ["-c", filter, streamLinesPath], out("jaq"));
    results.jq = benchmark("jq", "jq", ["-c", filter, streamLinesPath], out("jq"));

    for (const e of ["lina", "miller", "jaq", "jq"]) {
      const records = readFileSync(out(e), "utf8").trimEnd().split("\n");
      writeFileSync(out(e) + ".json", `[${records.join(",")}]`);
    }
    for (const e of ["miller", "jaq", "jq"]) verifyJsonParity(out("lina") + ".json", out(e) + ".json", e);

    workloads.push({
      id: "ndjson-stream",
      name: "NDJSON stream",
      category: "Streaming",
      inputFormat: "NDJSON",
      outputFormat: "NDJSON",
      inputMib: streamJsonMib,
      rows: streamOrders,
      inputLabel: `250k orders (${streamJsonMib} MiB)`,
      description: "Filter 250,000 orders, one JSON record per line, and return the ID, region and total for each paid order with a total of at least 100. All four tools read one record at a time.",
      scripts,
      results,
    });
  }

  // ---------------------------------------------------------------------------
  // Scaling series: JSON filter & reshape across 4 sizes (5k, 25k, 50k, 100k)
  // ---------------------------------------------------------------------------
  console.log("\n[Scaling] JSON filter & reshape across 4 sizes (9 engines)");
  const scaling = [];
  const fLinaScale = join(work, "filter.lina");
  const fDwScale = join(work, "filter.dwl");
  const fVrlScale = join(work, "filter.vrl");
  const fBloblScale = join(work, "filter.blobl");
  const fJsnScale = join(work, "filter.jsonata");
  const jqFilter = `[.[] | select(.status == "paid" and .total >= 100) | {id, region, total, itemCount: (.items | length)}]`;
  const yqFilter = `[.[] | select(.status == "paid" and .total >= 100) | {"id": .id, "region": .region, "total": .total, "itemCount": (.items | length)}]`;

  for (const [count, targetPath] of scalePaths) {
    if (count === 50000) {
      const w2 = workloads.find(w => w.id === "json-filter");
      scaling.push({ rows: count, inputMib: w2.inputMib, results: w2.results });
      continue;
    }
    const mib = Number((statSync(targetPath).size / 1048576).toFixed(2));
    console.log(`  Size ${count} orders (${mib} MiB):`);
    const out = (e) => join(work, `out-scale-${count}-${e}.json`);
    const res = {};
    res.lina = benchmark("lina", "lina", ["run", "-f", fLinaScale, "-i", `payload=${targetPath}`], out("lina"), 3);
    res.dataweave = benchmark("dataweave", "dw", ["run", "-f", fDwScale, "-i", `payload=${targetPath}`], out("dw"), 3);
    res.jaq = benchmark("jaq", "jaq", ["-c", jqFilter, targetPath], out("jaq"), 3);
    res.vrl = benchmark("vrl", vectorBin, ["vrl", "--input", targetPath, "--program", fVrlScale], out("vrl"), 3);
    res.bloblang = benchmark("bloblang", "benthos", ["blobl", "--max-token-length", "30000000", "-i", targetPath, "-f", fBloblScale], out("bloblang"), 3);
    res.miller = benchmark("miller", "mlr", ["--ijson", "--ojson", "filter", '$status == "paid" && $total >= 100', "then", "put", "$itemCount = length($items)", "then", "cut", "-f", "id,region,total,itemCount", targetPath], out("miller"), 3);
    res.jq = benchmark("jq", "jq", ["-c", jqFilter, targetPath], out("jq"), 3);
    res.yq = benchmark("yq", "yq", ["-o=json", "-I=0", yqFilter, targetPath], out("yq"), 3);
    res.jsonata = benchmark("jsonata", "node", [jsonataRunner, fJsnScale, targetPath], out("jsonata"), 3);
    for (const e of ["dw", "jaq", "vrl", "bloblang", "miller", "jq", "yq", "jsonata"]) verifyJsonParity(out("lina"), out(e), e);
    scaling.push({ rows: count, inputMib: mib, results: res });
  }

  const snapshot = {
    generatedAt: new Date().toISOString().slice(0, 10),
    runsPerCase: RUNS,
    hardware: getHardware(),
    engines: getEngineMeta(),
    workloads,
    scaling,
  };
  return withMule ? measureMule(snapshot, xml, worker) : snapshot;
}

// Read the actual components measured by Mule, including the script directives.
// The harness owns the simple flow wrappers and fails if a component is missing.
function flowComponent(xml, flow) {
  const opening = `<flow name="${flow}">`;
  const start = xml.indexOf(opening);
  const end = xml.indexOf("</flow>", start);
  if (start < 0 || end < 0 || xml.lastIndexOf(opening) !== start) throw new Error(`Expected one flow named ${flow}`);
  const component = xml.slice(start + opening.length, end).trim();
  const tag = flow.startsWith("dw-") ? "ee:transform" : "lina:transform";
  if (!component.startsWith(`<${tag}`) || !component.endsWith(`</${tag}>`)) {
    throw new Error(`Expected ${tag} in ${flow}`);
  }
  return component;
}

function measureMule(snapshot, xml, { revision, ...worker }) {
  const { workloads, scaling } = snapshot;
  const cli = snapshot.engines.find(e => e.id === "lina");
  if (cli.sha256 !== worker.workerSha256 || cli.version.split(" ")[0] !== worker.workerVersion) {
    throw new Error("Mule worker differs from the measured CLI. Run the full suite with --with-mule.");
  }
  if (!revision) cli.version = worker.workerVersion + (worker.bundled ? " (bundled)" : " (local build)");
  // Keep the measured scripts in sync across runtimes without editing the
  // connector checkout. Mule supplies reader settings on the event as well.
  const connector = join(work, "connector");
  for (const entry of ["mvnw", ".mvn", "pom.xml", "icon", "src"]) {
    cpSync(join(muleConnectorDir, entry), join(connector, entry), { recursive: true });
  }
  const csv = workloads.find(w => w.id === "csv-to-json").scripts;
  const sort = workloads.find(w => w.id === "json-sort").scripts;
  for (const [flow, script] of [
    ["dw-json-sort", sort.dataweave],
    ["lina-json-sort", sort.lina],
    ["dw-csv-to-json", csv.dataweave.replace("indent=false", "indent=false, deferred=true")],
    ["lina-csv-to-json", csv.lina],
  ]) {
    const source = flowComponent(xml, flow);
    let measured = source.replace(/<!\[CDATA\[[\s\S]*?\]\]>/, () => `<![CDATA[${script}]]>`);
    if (!measured.includes(script)) throw new Error(`Missing script in ${flow}`);
    if (flow === "lina-csv-to-json" && !measured.includes('streaming="true"')) {
      measured = measured.replace("<lina:transform ", '<lina:transform streaming="true" ');
    }
    xml = xml.replace(source, () => measured);
  }
  writeFileSync(join(connector, "src/test/resources/bench-mule-config.xml"), xml);
  const harness = join(connector, "src/test/java/de/ralsr/lina/mule/MuleBenchmarks.java");
  const runner = readFileSync(harness, "utf8").replace('MediaType.parse("application/csv")',
    'MediaType.parse("application/csv; streaming=true")');
  if (!runner.includes('MediaType.parse("application/csv; streaming=true")')) {
    throw new Error("Missing CSV reader configuration in MuleBenchmarks.java");
  }
  writeFileSync(harness, runner);
  // The local harness and flow definitions differ from the connector checkout.
  const small = join(work, "orders-small.json");
  writeFileSync(small, JSON.stringify(generateOrders(25)) + "\n");
  console.log("\n[Mule 4] Measuring warm Transform Message and Lina connector flows");
  execFileSync("./mvnw", [
    "--batch-mode", "--no-transfer-progress", "test", "-Dtest=MuleBenchmarks",
    "-DrunMuleBench=true", "-Dmule.test.timeoutSecs=600", `-DmuleBenchDir=${work}`,
  ], { cwd: connector, stdio: "inherit" });

  const mule = JSON.parse(readFileSync(join(work, "mule-results.json"), "utf8"));
  const engines = snapshot.engines.filter(e => !e.sharedJvm);
  engines.splice(2, 0,
    {
      id: "mule-lina", name: "Mule Lina Connector",
      version: `Connector ${mule.connectorVersion} (Lina ${worker.workerVersion})`,
      runtime: "Mule 4 · isolated native workers (warm)",
      formats: ["JSON", "XML", "CSV", "YAML", "NDJSON", "10+ more"],
      streaming: true, sharedJvm: true, color: "#1f74d1", darkColor: "#8cc4ff",
    },
    {
      id: "mule-dw", name: "Mule Transform Message",
      version: `Mule ${mule.muleRuntimeVersion} (DW ${mule.dataWeaveVersion})`,
      runtime: "Mule 4 · in-JVM DataWeave (warm)",
      formats: ["JSON", "XML", "CSV", "YAML", "NDJSON", "more"],
      streaming: true, sharedJvm: true, color: "#955a00", darkColor: "#e0a050",
    }
  );

  // Always use an independent CLI reference, including the small payload and
  // every scaling input. The 50k point reuses the measured filter case.
  const inputs = {
    "json-filter": "orders-50k.json", "json-groupby": "orders-50k.json",
    "json-sort": "orders-25k.json", "json-join": "orders-25k.json",
    "csv-to-json": "users-100k.csv", "xml-to-json": "orders-25k.xml",
    "xml-to-xml": "orders-25k.xml", "json-stream": "orders-250k.json",
    "api-small": "orders-small.json", "scale-5000": "orders-5000.json",
    "scale-25000": "orders-25k.json", "scale-100000": "orders-100000.json",
  };
  if (Object.keys(inputs).sort().join() !== Object.keys(mule.workloads).sort().join()) {
    throw new Error("The set of measured Mule workloads does not match the benchmark cases");
  }
  const verified = {};
  for (const [id, input] of Object.entries(inputs)) {
    const filter = id === "api-small" || id.startsWith("scale-");
    const workload = workloads.find(w => w.id === (filter ? "json-filter" : id));
    const script = join(work, `ref-${id}.lina`);
    const ref = join(work, `ref-${id}.out`);
    writeFileSync(script, workload.scripts.lina);
    const args = ["run", "-f", script, "-i", `payload=${join(work, input)}`];
    if (id === "json-stream") args.push("--stream");
    if (id === "json-join") args.push("-i", `customers=${join(work, "customers.json")}`);
    writeFileSync(ref, execFileSync("lina", args, { maxBuffer: 128 * 1024 * 1024 }));
    verified[id] = {};
    for (const suffix of ["lina", "dw"]) {
      const engine = `mule-${suffix}`;
      const stats = mule.workloads[id][engine];
      if (!stats?.runs?.length || !stats.runs.every(t => Number.isFinite(t) && t > 0)) {
        throw new Error(`Missing or invalid timing for ${id}/${engine}`);
      }
      const parity = workload.outputFormat === "XML" ? verifyXmlParity : verifyJsonParity;
      parity(ref, join(work, `out-mule-${id}-${suffix}`), `${id}/${engine}`);
      verified[id][engine] = { ...stats, rssMib: null };
      if (!filter) {
        workload.scripts[engine] = flowComponent(xml, `${suffix}-${id}`);
        workload.results[engine] = verified[id][engine];
      }
    }
    const a = verified[id]["mule-lina"], b = verified[id]["mule-dw"];
    if (a.runs.length !== b.runs.length || a.warmups !== b.warmups) throw new Error(`Unequal trials for ${id}`);
    console.log(`  Verified both Mule outputs for ${id}`);
  }
  for (const point of scaling) {
    const pair = verified[point.rows === 50000 ? "json-filter" : `scale-${point.rows}`];
    if (!pair) throw new Error(`Missing Mule scaling case for ${point.rows}`);
    Object.assign(point.results, pair);
  }

  return {
    ...snapshot, engines,
    warmFlows: {
      measuredAt: new Date().toISOString().slice(0, 10),
      muleRuntimeVersion: mule.muleRuntimeVersion, dataWeaveVersion: mule.dataWeaveVersion,
      javaVersion: mule.javaVersion, connectorVersion: mule.connectorVersion, connectorRevision: null, workerRevision: revision, ...worker,
      smallApiWorkload: {
        id: "api-small", name: "Small REST API payload",
        inputLabel: `25 orders (${(statSync(small).size / 1024).toFixed(1)} KiB)`,
        inputFormat: "JSON", outputFormat: "JSON",
        description: "Filter and project 25 JSON orders in a warm flow. HTTP transport is excluded.",
        results: verified["api-small"],
      },
    },
  };
}

try {
  const output = run();
  writeFileSync(outPath, JSON.stringify(output, null, 2) + "\n");
  console.log(`\nWrote ${output.engines.length}-engine benchmark results to ${outPath}`);
} finally {
  rmSync(work, { recursive: true, force: true });
}
