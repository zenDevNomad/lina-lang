#!/usr/bin/env node
// Reproducible 1-to-1 benchmark harness comparing Lina against DataWeave, jq, yq,
// JSONata, and xsltproc on deterministic seeded datasets.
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
  const dwRaw = versionLine("dw", ["--version"]);
  const dwCli = dwRaw.match(/Command Line\s*:\s*(\S+)/)?.[1] ?? "2.12.1";
  const dwRt = dwRaw.match(/Runtime\s*:\s*(\S+)/)?.[1] ?? "2.12.2";
  const jqVer = versionLine("jq", ["--version"]).replace(/^jq-/, "");
  const yqVer = versionLine("yq", ["--version"]).match(/v?(\d+\.\d+\.\d+)/)?.[1] ?? "4.x";
  const xsltRaw = versionLine("xsltproc", ["--version"]);
  const libxslt = xsltRaw.match(/libxslt\s+(\d+)/)?.[1] ?? "";
  const jsonataPkg = JSON.parse(readFileSync(join(dirname(jsonataModule), "package.json"), "utf8"));
  const linaVer = versionLine("lina", ["--version"]).replace(/^lina\s+/, "");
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
        # macOS ru_maxrss is in bytes; Linux is in KiB.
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
  const a = JSON.stringify(normalizeNumbers(JSON.parse(readFileSync(refPath, "utf8"))));
  const b = JSON.stringify(normalizeNumbers(JSON.parse(readFileSync(testPath, "utf8"))));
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

  // Generate shared datasets
  const tinyJson = join(work, "tiny.json");
  writeFileSync(tinyJson, '{"ok":true}\n');
  const tinyXml = join(work, "tiny.xml");
  writeFileSync(tinyXml, '<?xml version="1.0" encoding="UTF-8"?><ok>true</ok>\n');

  const orders25kPath = join(work, "orders-25k.json");
  writeFileSync(orders25kPath, JSON.stringify(generateOrders(25000)));
  const orders25kMib = Number((statSync(orders25kPath).size / 1048576).toFixed(2));

  const orders50kPath = join(work, "orders-50k.json");
  writeFileSync(orders50kPath, JSON.stringify(generateOrders(50000)));
  const orders50kMib = Number((statSync(orders50kPath).size / 1048576).toFixed(2));

  const customersPath = join(work, "customers.json");
  writeFileSync(customersPath, JSON.stringify(generateCustomers(2000)));
  const customersMib = Number((statSync(customersPath).size / 1048576).toFixed(2));

  const csvPath = join(work, "users-100k.csv");
  writeCsv(csvPath, 100000);
  const csvMib = Number((statSync(csvPath).size / 1048576).toFixed(2));

  const xmlPath = join(work, "orders-25k.xml");
  writeOrdersXml(xmlPath, 25000);
  const xmlMib = Number((statSync(xmlPath).size / 1048576).toFixed(2));

  // Streaming large JSON (250k orders ~ 48 MiB)
  const streamJsonPath = join(work, "orders-250k.json");
  writeFileSync(streamJsonPath, JSON.stringify(generateOrders(250000)));
  const streamJsonMib = Number((statSync(streamJsonPath).size / 1048576).toFixed(2));

  console.log(`Datasets: orders50k=${orders50kMib} MiB, customers=${customersMib} MiB, csv100k=${csvMib} MiB, xml25k=${xmlMib} MiB, stream250k=${streamJsonMib} MiB`);

  const scriptFile = (name, content) => {
    const p = join(work, name);
    writeFileSync(p, content);
    return p;
  };

  const workloads = [];

  // ---------------------------------------------------------------------------
  // 1. Cold CLI Startup
  // ---------------------------------------------------------------------------
  {
    console.log("\n[1/9] Cold CLI startup");
    const scripts = {
      lina: `%lina 0.1\noutput application/json indent=false\n---\npayload`,
      dataweave: `%dw 2.0\noutput application/json indent=false\n---\npayload`,
      jq: `.`,
      yq: `.`,
      jsonata: `$`,
      xsltproc: `<xsl:stylesheet version="1.0" xmlns:xsl="http://www.w3.org/1999/XSL/Transform">\n  <xsl:template match="/"><xsl:copy-of select="."/></xsl:template>\n</xsl:stylesheet>`,
    };
    const fLina = scriptFile("startup.lina", scripts.lina);
    const fDw = scriptFile("startup.dwl", scripts.dataweave);
    const fJsn = scriptFile("startup.jsonata", scripts.jsonata);
    const fXsl = scriptFile("startup.xsl", scripts.xsltproc);

    const results = {};
    const out = (e) => join(work, `out-startup-${e}`);
    results.lina = benchmark("lina", "lina", ["run", "-f", fLina, "-i", `payload=${tinyJson}`], out("lina"));
    results.dataweave = benchmark("dataweave", "dw", ["run", "-f", fDw, "-i", `payload=${tinyJson}`], out("dw"));
    results.jq = benchmark("jq", "jq", ["-c", scripts.jq, tinyJson], out("jq"));
    results.yq = benchmark("yq", "yq", ["-o=json", "-I=0", scripts.yq, tinyJson], out("yq"));
    results.jsonata = benchmark("jsonata", "node", [jsonataRunner, fJsn, tinyJson], out("jsonata"));
    results.xsltproc = benchmark("xsltproc", "xsltproc", [fXsl, tinyXml], out("xsltproc"));

    for (const e of ["dw", "jq", "yq", "jsonata"]) verifyJsonParity(out("lina"), out(e), e);

    workloads.push({
      id: "startup",
      name: "Cold CLI startup",
      category: "Startup",
      inputFormat: "JSON / XML",
      outputFormat: "JSON / XML",
      inputMib: 0.0,
      inputLabel: "11 B",
      description: "Process spawn, script parse, and identity serialization on a 1-line document. Shows baseline startup latency and resident memory.",
      scripts,
      results,
    });
  }

  // ---------------------------------------------------------------------------
  // 2. JSON Filter & Reshape (50k orders ~9.6 MiB)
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
      jq: `[.[] | select(.status == "paid" and .total >= 100) | {id, region, total, itemCount: (.items | length)}]`,
      yq: `[.[] | select(.status == "paid" and .total >= 100) | {"id": .id, "region": .region, "total": .total, "itemCount": (.items | length)}]`,
      jsonata: `$[status = "paid" and total >= 100].{"id": id, "region": region, "total": total, "itemCount": $count(items)}`,
    };
    const fLina = scriptFile("filter.lina", scripts.lina);
    const fDw = scriptFile("filter.dwl", scripts.dataweave);
    const fJsn = scriptFile("filter.jsonata", scripts.jsonata);
    const out = (e) => join(work, `out-filter-${e}.json`);

    const results = {};
    results.lina = benchmark("lina", "lina", ["run", "-f", fLina, "-i", `payload=${orders50kPath}`], out("lina"));
    results.dataweave = benchmark("dataweave", "dw", ["run", "-f", fDw, "-i", `payload=${orders50kPath}`], out("dw"));
    results.jq = benchmark("jq", "jq", ["-c", scripts.jq, orders50kPath], out("jq"));
    results.yq = benchmark("yq", "yq", ["-o=json", "-I=0", scripts.yq, orders50kPath], out("yq"));
    results.jsonata = benchmark("jsonata", "node", [jsonataRunner, fJsn, orders50kPath], out("jsonata"));

    for (const e of ["dw", "jq", "yq", "jsonata"]) verifyJsonParity(out("lina"), out(e), e);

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
  // 3. JSON Group & Aggregate (50k orders ~9.6 MiB)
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
      jq: `group_by(.region) | map({key: .[0].region, value: {orders: length, revenue: (map(.total) | add)}}) | from_entries`,
      yq: `group_by(.region) | map({.[0].region: {"orders": length, "revenue": ([.[].total] | .[] as $x ireduce (0; . + $x))}}) | .[] as $i ireduce ({}; . * $i)`,
      jsonata: `$ { region: { "orders": $count($), "revenue": $sum(total) } }`,
    };

    const fLina = scriptFile("group.lina", scripts.lina);
    const fDw = scriptFile("group.dwl", scripts.dataweave);
    const fJsn = scriptFile("group.jsonata", scripts.jsonata);
    const out = (e) => join(work, `out-group-${e}.json`);

    const results = {};
    results.lina = benchmark("lina", "lina", ["run", "-f", fLina, "-i", `payload=${orders50kPath}`], out("lina"));
    results.dataweave = benchmark("dataweave", "dw", ["run", "-f", fDw, "-i", `payload=${orders50kPath}`], out("dw"));
    results.jq = benchmark("jq", "jq", ["-c", scripts.jq, orders50kPath], out("jq"));
    results.yq = benchmark("yq", "yq", ["-o=json", "-I=0", scripts.yq, orders50kPath], out("yq"));
    results.jsonata = benchmark("jsonata", "node", [jsonataRunner, fJsn, orders50kPath], out("jsonata"));

    for (const e of ["dw", "jq", "yq", "jsonata"]) verifyJsonParity(out("lina"), out(e), e);

    workloads.push({
      id: "json-groupby",
      name: "JSON groupBy & aggregate",
      category: "JSON",
      inputFormat: "JSON",
      outputFormat: "JSON",
      inputMib: orders50kMib,
      inputLabel: `50k orders (${orders50kMib} MiB)`,
      description: "Group all 50,000 orders by region and compute per-region order count and rounded total revenue.",
      scripts,
      results,
    });
  }

  // ---------------------------------------------------------------------------
  // 4. JSON Sort & Top 100 (25k orders ~4.2 MiB)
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
      jq: `[sort_by(-.total)[:100][] | {id, region, total}]`,
      yq: `sort_by(.total) | reverse | .[0:100] | [.[] | {"id": .id, "region": .region, "total": .total}]`,
      jsonata: `($^(>total))[[0..99]].{"id": id, "region": region, "total": total}`,
    };

    const fLina = scriptFile("sort.lina", scripts.lina);
    const fDw = scriptFile("sort.dwl", scripts.dataweave);
    const fJsn = scriptFile("sort.jsonata", scripts.jsonata);
    const out = (e) => join(work, `out-sort-${e}.json`);

    const results = {};
    results.lina = benchmark("lina", "lina", ["run", "-f", fLina, "-i", `payload=${orders25kPath}`], out("lina"));
    results.dataweave = benchmark("dataweave", "dw", ["run", "-f", fDw, "-i", `payload=${orders25kPath}`], out("dw"), 3);
    results.jq = benchmark("jq", "jq", ["-c", scripts.jq, orders25kPath], out("jq"));
    results.yq = benchmark("yq", "yq", ["-o=json", "-I=0", scripts.yq, orders25kPath], out("yq"));
    results.jsonata = benchmark("jsonata", "node", [jsonataRunner, fJsn, orders25kPath], out("jsonata"));

    for (const e of ["dw", "jq", "yq", "jsonata"]) verifyJsonParity(out("lina"), out(e), e);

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
  // 5. Multi-Input Join / Enrichment (25k orders + 2k customers)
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
    results.jq = benchmark("jq", "jq", ["-c", "--slurpfile", "customers", customersPath, scripts.jq, orders25kPath], out("jq"));
    results.yq = benchmark("yq", "yq", ["eval-all", "-o=json", "-I=0", scripts.yq, orders25kPath, customersPath], out("yq"), 3);
    results.jsonata = benchmark("jsonata", "node", [jsonataRunner, fJsn, orders25kPath, `customers=${customersPath}`], out("jsonata"));

    for (const e of ["dw", "jq", "yq", "jsonata"]) verifyJsonParity(out("lina"), out(e), e);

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
  // 6. CSV -> JSON Transform (100k rows ~3.2 MiB)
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
      yq: `[.[] | select(.active == true and .score >= 80) | {"id": .id, "region": .region, "score": .score}]`,
    };
    const fLina = scriptFile("csv.lina", scripts.lina);
    const fDw = scriptFile("csv.dwl", scripts.dataweave);
    const out = (e) => join(work, `out-csv-${e}.json`);

    const results = {};
    results.lina = benchmark("lina", "lina", ["run", "-f", fLina, "-i", `payload=${csvPath}`], out("lina"));
    results.dataweave = benchmark("dataweave", "dw", ["run", "-f", fDw, "-i", `payload=${csvPath}`], out("dw"));
    results.yq = benchmark("yq", "yq", ["-p=csv", "-o=json", "-I=0", scripts.yq, csvPath], out("yq"));

    for (const e of ["dw", "yq"]) verifyJsonParity(out("lina"), out(e), e);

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
  // 7. XML -> JSON Transform (25k orders ~5.5 MiB)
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
  // 9. Large JSON Streaming (250k orders ~48 MiB) — Time & Peak RSS!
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
      jq: `[.[] | select(.status == "paid" and .total >= 100) | {id, region, total}]`,
    };
    const fLina = scriptFile("stream.lina", scripts.lina);
    const fDw = scriptFile("stream.dwl", scripts.dataweave);
    const out = (e) => join(work, `out-stream-${e}.json`);

    const results = {};
    results.lina = benchmark("lina", "lina", ["run", "--stream", "-f", fLina, "-i", `payload=${streamJsonPath}`], out("lina"), 3);
    results.dataweave = benchmark("dataweave", "dw", ["run", "-f", fDw, "-i", `payload=${streamJsonPath}`], out("dw"), 3);
    results.jq = benchmark("jq", "jq", ["-c", scripts.jq, streamJsonPath], out("jq"), 3);

    for (const e of ["dw", "jq"]) verifyJsonParity(out("lina"), out(e), e);

    workloads.push({
      id: "json-stream",
      name: "Large JSON streaming",
      category: "Streaming",
      inputFormat: "JSON",
      outputFormat: "JSON",
      inputMib: streamJsonMib,
      inputLabel: `250k orders (${streamJsonMib} MiB)`,
      description: "Filter and reshape a ~48 MiB JSON array. Lina and DataWeave run in streaming mode (constant memory); jq materializes the array.",
      scripts,
      results,
    });
  }

  // ---------------------------------------------------------------------------
  // Scaling series: JSON filter & reshape across 4 sizes (5k, 25k, 50k, 100k)
  // ---------------------------------------------------------------------------
  console.log("\n[Scaling] JSON filter & reshape across 4 sizes");
  const scaling = [];
  const fLinaScale = join(work, "filter.lina");
  const fDwScale = join(work, "filter.dwl");
  const fJsnScale = join(work, "filter.jsonata");
  const jqFilter = `[.[] | select(.status == "paid" and .total >= 100) | {id, region, total, itemCount: (.items | length)}]`;
  const yqFilter = `[.[] | select(.status == "paid" and .total >= 100) | {"id": .id, "region": .region, "total": .total, "itemCount": (.items | length)}]`;

  for (const count of [5000, 25000, 50000, 100000]) {
    const p = join(work, `orders-${count}.json`);
    if (count === 50000) {
      // Reuse already-measured 50k numbers from workload 2
      const w2 = workloads.find(w => w.id === "json-filter");
      scaling.push({
        rows: count,
        inputMib: w2.inputMib,
        results: w2.results,
      });
      continue;
    }
    writeFileSync(p, JSON.stringify(generateOrders(count)));
    const mib = Number((statSync(p).size / 1048576).toFixed(2));
    console.log(`  Size ${count} orders (${mib} MiB):`);
    const out = (e) => join(work, `out-scale-${count}-${e}.json`);
    const res = {};
    res.lina = benchmark("lina", "lina", ["run", "-f", fLinaScale, "-i", `payload=${p}`], out("lina"), 3);
    res.dataweave = benchmark("dataweave", "dw", ["run", "-f", fDwScale, "-i", `payload=${p}`], out("dw"), 3);
    res.jq = benchmark("jq", "jq", ["-c", jqFilter, p], out("jq"), 3);
    res.yq = benchmark("yq", "yq", ["-o=json", "-I=0", yqFilter, p], out("yq"), 3);
    res.jsonata = benchmark("jsonata", "node", [jsonataRunner, fJsnScale, p], out("jsonata"), 3);
    for (const e of ["dw", "jq", "yq", "jsonata"]) verifyJsonParity(out("lina"), out(e), e);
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
  console.log(`\nWrote benchmark results to ${outPath}`);
} finally {
  rmSync(work, { recursive: true, force: true });
}
