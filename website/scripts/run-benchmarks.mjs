#!/usr/bin/env node
// Reproducible 1-to-1 benchmark harness comparing Lina against DataWeave, jaq,
// VRL, Bloblang, Miller, jq, yq, JSONata, and xsltproc on deterministic datasets.
//
// Usage: node website/scripts/run-benchmarks.mjs [output-json]
// Writes website/src/generated/benchmarks.json by default.

import { execFileSync, spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { cpus, tmpdir, totalmem } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const outPath = resolve(process.argv[2] ?? join(here, "../src/generated/benchmarks.json"));
const jsonataModule = process.env.JSONATA_PATH ?? "/tmp/lina-bench-tools/node_modules/jsonata/jsonata.js";
const vectorBin = process.env.VECTOR_BIN ?? "/tmp/lina-bench-tools/vector/vector-arm64-apple-darwin/bin/vector";

const RUNS = Number(process.env.BENCH_RUNS ?? 5);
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
  const dwCli = dwRaw.match(/Command Line\s*:\s*(\S+)/)?.[1] ?? "2.12.1";
  const dwRt = dwRaw.match(/Runtime\s*:\s*(\S+)/)?.[1] ?? "2.12.2";
  const jaqVer = versionLine("jaq", ["--version"]).replace(/^jaq\s+/, "");
  const vecVer = versionLine(vectorBin, ["--version"]).match(/vector\s+(\S+)/)?.[1] ?? "0.64.0";
  const benthosVer = versionLine("brew", ["list", "--versions", "benthos"]).split(/\s+/)[1] ?? "4.86.0";
  const mlrVer = versionLine("mlr", ["--version"]).replace(/^mlr\s+/, "");
  const jqVer = versionLine("jq", ["--version"]).replace(/^jq-/, "");
  const yqVer = versionLine("yq", ["--version"]).match(/v?(\d+\.\d+\.\d+)/)?.[1] ?? "4.x";
  const xsltRaw = versionLine("xsltproc", ["--version"]);
  const libxslt = xsltRaw.match(/libxslt\s+(\d+)/)?.[1] ?? "";
  const jsonataPkg = JSON.parse(readFileSync(join(dirname(jsonataModule), "package.json"), "utf8"));

  return [
    {
      id: "lina",
      name: "Lina",
      version: linaVer,
      runtime: "Rust native",
      formats: ["JSON", "XML", "CSV", "YAML", "NDJSON", "10+ more"],
      streaming: true,
      color: "#ef4b30",
      darkColor: "#ff745c",
    },
    {
      id: "dataweave",
      name: "DataWeave",
      version: `CLI ${dwCli} (RT ${dwRt})`,
      runtime: "GraalVM native",
      formats: ["JSON", "XML", "CSV", "YAML", "NDJSON", "more"],
      streaming: true,
      color: "#0073a8",
      darkColor: "#4fc3f7",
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
      color: "#2b6cb0",
      darkColor: "#7ab8ff",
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
      color: "#c97a16",
      darkColor: "#f3b15c",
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
const REGIONS = ["EU", "US", "APAC", "LATAM"];
const STATUSES = ["paid", "paid", "pending", "cancelled"];
const TIERS = ["gold", "silver", "bronze", "enterprise"];

function generateOrders(count) {
  const arr = new Array(count);
  for (let i = 0; i < count; i++) {
    const itemCount = (i % 3) + 1;
    const items = new Array(itemCount);
    for (let j = 0; j < itemCount; j++) {
      items[j] = {
        sku: `SKU-${String((i + j * 7) % 90).padStart(3, "0")}`,
        qty: (j % 3) + 1,
        price: Number((5.5 + ((i + j * 13) % 40)).toFixed(2)),
      };
    }
    arr[i] = {
      id: `ORD-${String(i).padStart(6, "0")}`,
      customerId: `C-${String(i % 2000).padStart(4, "0")}`,
      region: REGIONS[i % 4],
      status: STATUSES[i % 4],
      total: Number((15 + ((i * 737) % 48500) / 100).toFixed(2)),
      items,
    };
  }
  return arr;
}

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
import json, os, subprocess, sys, time
req = json.loads(sys.stdin.read())
cmd = [req["cmd"], *req["args"]]
out_path = req["outPath"]
runs = req["runs"]
warmup = req["warmup"]

def run_one():
    with open(out_path, "wb") as out_f, open(os.devnull, "rb") as devnull:
        t0 = time.perf_counter()
        p = subprocess.Popen(cmd, stdin=devnull, stdout=out_f, stderr=subprocess.PIPE)
        _, status, ru = os.wait4(p.pid, 0)
        dt_ms = (time.perf_counter() - t0) * 1000.0
        err = p.stderr.read().decode("utf-8", errors="replace")
        p.stderr.close()
        rc = os.waitstatus_to_exitcode(status)
        if rc != 0:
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

try {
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

  const streamJsonPath = join(work, "orders-250k.json");
  writeFileSync(streamJsonPath, JSON.stringify(generateOrders(250000)) + "\n");
  const streamJsonMib = Number((statSync(streamJsonPath).size / 1048576).toFixed(2));

  console.log(`Datasets: orders25k=${orders25kMib} MiB, orders50k=${orders50kMib} MiB, customers=${customersMib} MiB, csv100k=${csvMib} MiB, xml25k=${xmlMib} MiB, stream250k=${streamJsonMib} MiB`);

  const scriptFile = (name, content) => {
    const p = join(work, name);
    writeFileSync(p, content);
    return p;
  };

  const workloads = [];

  // ---------------------------------------------------------------------------
  // 1. Cold CLI Startup (all 10 engines)
  // ---------------------------------------------------------------------------
  {
    console.log("\n[1/9] Cold CLI startup");
    const scripts = {
      lina: `%lina 0.1\noutput application/json indent=false\n---\npayload`,
      dataweave: `%dw 2.0\noutput application/json indent=false\n---\npayload`,
      jaq: `.`,
      vrl: `.`,
      bloblang: `root = this`,
      miller: `mlr --ijson --ojson cat tiny.json`,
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
    console.log("\n[2/9] JSON filter & reshape (50,000 orders)");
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
    console.log("\n[3/9] JSON groupBy & aggregate (50,000 orders)");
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
    console.log(`\n[4/9] JSON sort & top 100 (25,000 orders, ${orders25kMib} MiB)`);
    const scripts = {
      lina: `%lina 0.1
output application/json indent=false
---
((payload orderBy (o) -> -o.total)[0 to 99])
  map (o) -> { id: o.id, region: o.region, total: o.total }`,
      dataweave: `%dw 2.0
output application/json indent=false
---
((payload orderBy (o) -> -o.total)[0 to 99])
  map (o) -> { id: o.id, region: o.region, total: o.total }`,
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
    console.log("\n[5/9] Multi-input join / enrichment (25k orders + 2k customers)");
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
    console.log("\n[6/9] CSV -> JSON transform (100,000 rows)");
    const scripts = {
      lina: `%lina 0.1
output application/json indent=false
---
(payload filter (r) -> r.active == "true" && (r.score as Number) >= 80)
  map (r) -> { id: r.id, region: r.region, score: r.score as Number }`,
      dataweave: `%dw 2.0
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
      description: "Parse a 100,000-row CSV with headers, filter active high-scoring records, coerce numeric types, and emit compact JSON.",
      scripts,
      results,
    });
  }

  // ---------------------------------------------------------------------------
  // 7. XML -> JSON Transform (25k orders ~3.7 MiB) — 3-way
  // ---------------------------------------------------------------------------
  {
    console.log("\n[7/9] XML -> JSON transform (25,000 XML orders)");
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
    console.log("\n[8/9] XML -> XML reshape (25,000 XML orders)");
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
      description: "Filter paid XML orders and reshape attributes and child elements into a compact XML summary. Direct 1-to-1 with XSLT.",
      scripts,
      results,
    });
  }

  // ---------------------------------------------------------------------------
  // 9. Large JSON Streaming (250k orders ~42 MiB) — 5-way Time & Peak RSS!
  // ---------------------------------------------------------------------------
  {
    console.log(`\n[9/9] Large JSON streaming (250,000 orders, ${streamJsonMib} MiB)`);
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
      name: "Large JSON streaming",
      category: "Streaming",
      inputFormat: "JSON",
      outputFormat: "JSON",
      inputMib: streamJsonMib,
      inputLabel: `250k orders (${streamJsonMib} MiB)`,
      description: "Filter and reshape a ~42 MiB JSON array. Lina, DataWeave, and Miller stream records; jaq and jq materialize the full array.",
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

  for (const count of [5000, 25000, 50000, 100000]) {
    if (count === 50000) {
      const w2 = workloads.find(w => w.id === "json-filter");
      scaling.push({ rows: count, inputMib: w2.inputMib, results: w2.results });
      continue;
    }
    const p = join(work, `orders-${count}.json`);
    if (count === 25000) {
      // Reuse orders25kPath
    } else {
      writeFileSync(p, JSON.stringify(generateOrders(count)) + "\n");
    }
    const targetPath = count === 25000 ? orders25kPath : p;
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

  const output = {
    generatedAt: new Date().toISOString().slice(0, 10),
    runsPerCase: RUNS,
    hardware: getHardware(),
    engines: getEngineMeta(),
    workloads,
    scaling,
  };

  writeFileSync(outPath, JSON.stringify(output, null, 2) + "\n");
  console.log(`\nWrote 10-engine benchmark results to ${outPath}`);
} finally {
  rmSync(work, { recursive: true, force: true });
}
