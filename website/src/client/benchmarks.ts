import { copy } from "./feedback";

interface RunStats {
  medianMs: number;
  minMs: number;
  maxMs: number;
  rssMib: number | null;
  runs: number[];
}

interface Engine {
  id: string;
  name: string;
  version: string;
  runtime: string;
  formats: string[];
  streaming: boolean;
}

interface Workload {
  id: string;
  name: string;
  inputFormat: string;
  outputFormat: string;
  inputMib: number;
  inputLabel: string;
  description: string;
  scripts: Record<string, string>;
  results: Record<string, RunStats>;
}

interface ScalingPoint {
  rows: number;
  inputMib: number;
  results: Record<string, RunStats>;
}

interface BenchData {
  engines: Engine[];
  workloads: Workload[];
  scaling: ScalingPoint[];
}

const archive = document.querySelector<HTMLDetailsElement>("#benchmark-archive")!;
document.querySelector('a[href="#benchmark-archive"]')?.addEventListener("click", () => { archive.open = true; });
if (location.hash === "#benchmark-archive") archive.open = true;
const filter = document.querySelector<HTMLInputElement>("#archive-filter");
filter?.addEventListener("input", () => {
  const query = filter.value.trim().toLowerCase();
  for (const row of archive.querySelectorAll<HTMLElement>("[data-version]")) {
    row.hidden = !row.dataset.version!.toLowerCase().includes(query);
  }
});

const sectionMenu = document.querySelector<HTMLDetailsElement>(".bench-index");
if (sectionMenu) {
  document.addEventListener("click", event => {
    const target = event.target as Element;
    if (!sectionMenu.contains(target) || target.closest("a")) sectionMenu.open = false;
  });
  document.addEventListener("keydown", event => {
    if (event.key === "Escape" && sectionMenu.open) {
      sectionMenu.open = false;
      sectionMenu.querySelector("summary")!.focus();
    }
  });
  sectionMenu.addEventListener("focusout", event => {
    if (event.relatedTarget && !sectionMenu.contains(event.relatedTarget as Node)) sectionMenu.open = false;
  });
}

const payloadEl = document.getElementById("bench-data");
if (payloadEl?.textContent) {
  const data: BenchData = JSON.parse(payloadEl.textContent);
  const engineMap = new Map(data.engines.map(e => [e.id, e]));

  const baselineId = data.engines.find(e => e.id === "lina" || e.id === "mule-lina")!.id;
  const params = new URLSearchParams(location.search);
  let activeMetric: "time" | "rss" | "throughput" = "time";
  let scalingMetric: "time" | "rss" = "time";
  let matrixMetric: "time" | "rss" = "time";
  const hiddenSeries = new Set<string>(["yq"]);


  const fmtMs = (ms: number) => (ms >= 1000 ? `${(ms / 1000).toFixed(2)} s` : `${ms.toFixed(ms < 2 ? 2 : 1)} ms`);
  const fmtRss = (mib: number | null) =>
    mib === null ? "Shared JVM" : mib >= 1024 ? `${(mib / 1024).toFixed(2)} GiB` : `${mib.toFixed(1)} MiB`;
  const fmtThroughput = (mib: number, ms: number) =>
    mib > 0 && ms > 0 ? `${(mib / (ms / 1000)).toFixed(1)} MiB/s` : "—";

  // Elements
  const workload = document.querySelector<HTMLSelectElement>("#workload")!;
  const logScale = document.querySelector<HTMLInputElement>("#log-scale")!;
  const metricButtons = [...document.querySelectorAll<HTMLButtonElement>("[data-metric]")];
  const scalingMetricButtons = [...document.querySelectorAll<HTMLButtonElement>("[data-scaling-metric]")];
  const matrixMetricButtons = [...document.querySelectorAll<HTMLButtonElement>("[data-matrix-metric]")];
  const legendButtons = [...document.querySelectorAll<HTMLButtonElement>("[data-series]")];

  const descEl = document.getElementById("exp-desc")!;
  const metaEl = document.getElementById("exp-meta")!;
  const barsEl = document.getElementById("exp-bars")!;
  const outlierEl = document.getElementById("exp-outlier")!;
  const unsupportedEl = document.getElementById("exp-unsupported")!;
  const comparison = document.querySelector<HTMLSelectElement>("#compare-engine")!;
  const linaLabelEl = document.getElementById("code-lina-label")!;
  const linaCodeEl = document.getElementById("code-lina")!;
  const otherLabelEl = document.getElementById("code-other-label")!;
  const otherCodeEl = document.getElementById("code-other")!;
  const scalingSvg = document.getElementById("scaling-svg")!;
  const scalingReadout = document.getElementById("scaling-readout")!;
  const matrixBody = document.getElementById("matrix-body")!;

  const requestedWorkload = params.get("workload");
  if (requestedWorkload && data.workloads.some(w => w.id === requestedWorkload)) workload.value = requestedWorkload;
  const requestedMetric = params.get("metric");
  if (requestedMetric === "throughput" || (requestedMetric === "rss" && matrixBody)) activeMetric = requestedMetric;
  logScale.checked = params.get("scale") === "log";

  function activeWorkload(): Workload {
    return data.workloads.find(w => w.id === workload.value)!;
  }

  function renderExplorer() {
    const w = activeWorkload();
    descEl.textContent = w.description;
    metaEl.textContent = `${w.inputFormat} → ${w.outputFormat} · ${w.inputLabel}`;

    const tpBtn = metricButtons.find(b => b.dataset.metric === "throughput");
    if (tpBtn) {
      tpBtn.disabled = w.inputMib <= 0;
      if (w.inputMib <= 0 && activeMetric === "throughput") activeMetric = "time";
    }
    metricButtons.forEach(b => b.setAttribute("aria-pressed", String(b.dataset.metric === activeMetric)));

    const entries = Object.entries(w.results)
      .map(([id, stats]) => ({
        id,
        engine: engineMap.get(id)!,
        stats,
        val:
          activeMetric === "time"
            ? stats.medianMs
            : activeMetric === "rss"
              ? (stats.rssMib ?? 0)
              : w.inputMib / (stats.medianMs / 1000),
      }));

    entries.sort((a, b) => activeMetric === "throughput" ? b.val - a.val : a.val - b.val);

    const maxVal = Math.max(...entries.map(e => e.val));
    const minVal = Math.min(...entries.map(e => e.val));
    outlierEl.hidden = logScale.checked || activeMetric !== "time" || maxVal / minVal <= 25;
    outlierEl.textContent = "The times span more than 25×. Use the log scale to see the shorter bars in detail.";

    const baseline = entries.find(e => e.id === baselineId)!;
    const scale = (value: number) => logScale.checked ? Math.log1p(value) : value;
    barsEl.replaceChildren();
    for (const item of entries) {
      const pct = 100 * scale(item.val) / scale(maxVal);
      const primary =
        activeMetric === "time"
          ? fmtMs(item.stats.medianMs)
          : activeMetric === "rss"
            ? fmtRss(item.stats.rssMib)
            : fmtThroughput(w.inputMib, item.stats.medianMs);

      const secondaryDetail =
        activeMetric === "rss"
          ? fmtMs(item.stats.medianMs)
          : item.stats.rssMib === null
            ? "warm JVM"
            : fmtRss(item.stats.rssMib);

      const ratio = item.val / baseline.val;
      const detail = item.id === baselineId ? "Baseline" : `${ratio.toFixed(ratio < 2 ? 2 : 1)}×`;
      const relHtml = `${detail}<span> · ${secondaryDetail}</span>`;
      const isHighlight = item.id === baselineId;
      const row = document.createElement("div");
      row.className = `bar-row${isHighlight ? " is-lina" : ""}`;
      row.innerHTML = `
        <div class="bar-engine">
          <span class="bar-engine-name">${item.engine.name}</span>
          <span class="bar-engine-rt">${item.engine.runtime}</span>
        </div>
        <div class="bar-track" role="img" aria-label="${item.engine.name}: ${primary}">
          <div class="bar-fill" style="width:${pct.toFixed(2)}%"></div>
        </div>
        <div class="bar-nums">
          <span class="bar-primary">${primary}</span>
          <span class="bar-secondary">${relHtml}</span>
        </div>
      `;
      barsEl.appendChild(row);
    }

    // Unsupported / omitted engines note
    const missing = data.engines.filter(e => !w.results[e.id]);
    if (missing.length) {
      unsupportedEl.hidden = false;
      unsupportedEl.innerHTML = `<span>No measurement for this selection</span>${missing.map(e => `<span class="unsupported-chip">${e.name}</span>`).join("")}`;
    } else {
      unsupportedEl.hidden = true;
    }

    const others = data.engines
      .map(e => e.id)
      .filter(id => id !== baselineId && w.scripts[id]);
    const selected = comparison.value || params.get("compare") || "dataweave";
    comparison.replaceChildren(...others.map(id => new Option(engineMap.get(id)!.name, id)));
    if (others.includes(selected)) comparison.value = selected;
    renderCodePair(w);
  }

  function renderCodePair(w: Workload) {
    const other = engineMap.get(comparison.value)!;
    const lina = engineMap.get(baselineId)!;
    linaLabelEl.textContent = `${lina.name} · ${lina.version}`;
    linaCodeEl.textContent = w.scripts[lina.id];
    otherLabelEl.textContent = `${other.name} · ${other.version}`;
    otherCodeEl.textContent = w.scripts[other.id];
  }

  function renderScaling() {
    scalingMetricButtons.forEach(b =>
      b.setAttribute("aria-pressed", String(b.dataset.scalingMetric === scalingMetric))
    );
    const seriesIds = legendButtons.map(b => b.dataset.series!).filter(id => !hiddenSeries.has(id));
    legendButtons.forEach(b => {
      const visible = seriesIds.includes(b.dataset.series!);
      b.disabled = visible && seriesIds.length === 1;
      b.setAttribute("aria-pressed", String(visible));
    });
    const W = 760;
    const H = 310;
    const longest = Math.max(...seriesIds.map(id => engineMap.get(id)!.name.length));
    const pad = { top: 20, right: longest * 7 + 24, bottom: 44, left: 68 };
    const plotW = W - pad.left - pad.right;
    const plotH = H - pad.top - pad.bottom;

    const maxX = Math.max(...data.scaling.map(p => p.inputMib));
    const vals: number[] = [];
    for (const pt of data.scaling) {
      for (const id of seriesIds) {
        const st = pt.results[id];
        if (st) {
          const v = scalingMetric === "time" ? st.medianMs : st.rssMib;
          if (v !== null) vals.push(v);
        }
      }
    }
    const rawMaxY = Math.max(...vals, 10);
    const niceStep = Math.pow(10, Math.floor(Math.log10(rawMaxY / 4)));
    const maxY = Math.ceil(rawMaxY / niceStep) * niceStep;

    const sx = (x: number) => pad.left + (x / maxX) * plotW;
    const sy = (y: number) => pad.top + plotH - (y / maxY) * plotH;

    let svg = "";
    const ticks = 4;
    for (let i = 0; i <= ticks; i++) {
      const v = (maxY / ticks) * i;
      const y = sy(v);
      const label = scalingMetric === "time" ? (v >= 1000 ? `${(v / 1000).toFixed(1)}s` : `${Math.round(v)}ms`) : `${Math.round(v)} MiB`;
      svg += `<line class="grid-line" x1="${pad.left}" y1="${y.toFixed(1)}" x2="${W - pad.right}" y2="${y.toFixed(1)}"/>`;
      svg += `<text x="${pad.left - 10}" y="${(y + 4).toFixed(1)}" text-anchor="end" font-size="11">${label}</text>`;
    }

    svg += `<line class="axis-line" x1="${pad.left}" y1="${pad.top + plotH}" x2="${W - pad.right}" y2="${pad.top + plotH}"/>`;
    for (const pt of data.scaling) {
      const x = sx(pt.inputMib);
      svg += `<line class="axis-line" x1="${x.toFixed(1)}" y1="${pad.top + plotH}" x2="${x.toFixed(1)}" y2="${pad.top + plotH + 5}"/>`;
      svg += `<text x="${x.toFixed(1)}" y="${pad.top + plotH + 22}" text-anchor="middle" font-size="11">${pt.inputMib} MiB</text>`;
      svg += `<text x="${x.toFixed(1)}" y="${pad.top + plotH + 36}" text-anchor="middle" font-size="10">${(pt.rows / 1000).toFixed(0)}k rows</text>`;
    }

    const names: { y: number; name: string; own: string }[] = [];
    for (const id of seriesIds) {
      const eng = engineMap.get(id)!;
      const own = id === "lina" || id === "mule-lina" ? " is-lina" : "";
      const pts = data.scaling
        .map(pt => {
          const st = pt.results[id];
          if (!st) return null;
          const v = scalingMetric === "time" ? st.medianMs : st.rssMib;
          if (v === null) return null;
          return { x: sx(pt.inputMib), y: sy(v), v, pt, st };
        })
        .filter((p): p is NonNullable<typeof p> => p !== null);
      if (!pts.length) continue;
      const d = pts.map((p, idx) => `${idx === 0 ? "M" : "L"}${p.x.toFixed(1)},${p.y.toFixed(1)}`).join(" ");
      svg += `<path class="series-line${own}" d="${d}"/>`;
      names.push({ y: pts.at(-1)!.y, name: eng.name, own });
      for (const p of pts) {
        const valText = scalingMetric === "time" ? fmtMs(p.v) : fmtRss(p.v);
        const memNote = p.st.rssMib === null ? "warm Mule 4 JVM" : fmtRss(p.st.rssMib);
        const info = `${eng.name} at ${p.pt.rows.toLocaleString()} orders (${p.pt.inputMib} MiB): ${fmtMs(p.st.medianMs)} · ${memNote}`;
        svg += `<circle class="series-point${own}" cx="${p.x.toFixed(1)}" cy="${p.y.toFixed(1)}" r="${own ? 5.5 : 4}" tabindex="0" role="img" aria-label="${info}" data-info="${info}"><title>${eng.name}: ${valText}</title></circle>`;
      }
    }

    // Each line has its name at its end. Names move apart where lines end close together.
    names.sort((a, b) => a.y - b.y);
    let free = -Infinity;
    for (const item of names) free = item.y = Math.max(item.y, free + 14);
    free = pad.top + plotH;
    for (const item of names.toReversed()) { item.y = Math.min(item.y, free); free = item.y - 14; }
    for (const { y, name, own } of names) svg += `<text class="series-name${own}" x="${W - pad.right + 12}" y="${(y + 4).toFixed(1)}" font-size="11.5">${name}</text>`;

    scalingSvg.setAttribute("viewBox", `0 0 ${W} ${H}`);
    scalingSvg.innerHTML = svg;

    scalingSvg.querySelectorAll<SVGCircleElement>(".series-point").forEach(dot => {
      const show = () => {
        scalingReadout.textContent = dot.dataset.info ?? "";
      };
      dot.addEventListener("mouseenter", show);
      dot.addEventListener("focus", show);
    });
  }

  function renderMatrix() {
    matrixMetricButtons.forEach(b =>
      b.setAttribute("aria-pressed", String(b.dataset.matrixMetric === matrixMetric))
    );
    const cli = data.engines;
    matrixBody.innerHTML = "";
    for (const w of data.workloads) {
      const tr = document.createElement("tr");
      function value(id: string) {
        const stats = w.results[id];
        return (matrixMetric === "time" ? stats?.medianMs : stats?.rssMib) ?? null;
      }
      const minimum = Math.min(...cli.map(engine => value(engine.id) ?? Infinity));
      const baseline = value("lina")!;
      let cells = `<th scope="row">${w.name}<span class="row-sub">${w.inputLabel}</span></th>`;
      for (const engine of cli) {
        const v = value(engine.id);
        if (v === null) {
          cells += `<td class="na">—</td>`;
          continue;
        }
        const isBest = v === minimum;
        const ratio = v / baseline;
        const sub = `${ratio.toFixed(ratio < 2 ? 2 : 1)}×`;
        cells += `<td class="num${isBest ? " best" : ""}">${matrixMetric === "time" ? fmtMs(v) : fmtRss(v)}<span class="ratio">${sub}</span></td>`;
      }
      tr.innerHTML = cells;
      matrixBody.appendChild(tr);
    }
  }

  // Share the visible workload without adding a history entry for every edit.
  function shareSelection() {
    const url = new URL(location.href);
    url.searchParams.set("workload", workload.value);
    url.searchParams.set("metric", activeMetric);
    if (logScale.checked) url.searchParams.set("scale","log");
    else url.searchParams.delete("scale");
    if (matrixBody) url.searchParams.set("compare", comparison.value);
    url.hash = "explorer";
    history.replaceState(null,"",url);
  }
  function updateExplorer() {
    renderExplorer();
    shareSelection();
  }
  workload.onchange = logScale.onchange = updateExplorer;
  comparison.onchange = () => {
    renderCodePair(activeWorkload());
    shareSelection();
  };
  metricButtons.forEach(btn =>
    btn.addEventListener("click", () => {
      activeMetric = btn.dataset.metric as "time" | "rss" | "throughput";
      updateExplorer();
    })
  );
  scalingMetricButtons.forEach(btn =>
    btn.addEventListener("click", () => {
      scalingMetric = btn.dataset.scalingMetric as "time" | "rss";
      renderScaling();
    })
  );
  matrixMetricButtons.forEach(btn =>
    btn.addEventListener("click", () => {
      matrixMetric = btn.dataset.matrixMetric as "time" | "rss";
      renderMatrix();
    })
  );
  legendButtons.forEach(btn =>
    btn.addEventListener("click", () => {
      const id = btn.dataset.series!;
      if (hiddenSeries.has(id)) {
        hiddenSeries.delete(id);
      } else {
        hiddenSeries.add(id);
      }
      renderScaling();
    })
  );

  // Copy buttons
  const copyMap: Record<string, string> = {
    "copy-lina": "code-lina",
    "copy-other": "code-other",
    "copy-repro": "repro-command",
  };
  for (const [btnId, targetId] of Object.entries(copyMap)) {
    document.getElementById(btnId)?.addEventListener("click", () => {
      const el = document.getElementById(targetId);
      if (el?.textContent) copy(el.textContent, "Copied");
    });
  }

  renderExplorer();
  renderScaling();
  if (matrixBody) renderMatrix();

  // Edge fade shadows for horizontally scrollable tables
  const shells = [...document.querySelectorAll<HTMLElement>("[data-scroll-shell]")];
  const syncShell = (shell: HTMLElement) => {
    const wrap = shell.querySelector<HTMLElement>(".table-wrap");
    if (!wrap) return;
    const maxScroll = Math.max(0, wrap.scrollWidth - wrap.clientWidth);
    const overflows = maxScroll > 4;
    shell.dataset.canLeft = String(overflows && wrap.scrollLeft > 4);
    shell.dataset.canRight = String(overflows && wrap.scrollLeft < maxScroll - 4);
  };
  for (const shell of shells) {
    const wrap = shell.querySelector<HTMLElement>(".table-wrap");
    if (!wrap) continue;
    wrap.addEventListener("scroll", () => syncShell(shell), { passive: true });
    syncShell(shell);
  }
  window.addEventListener("resize", () => shells.forEach(syncShell), { passive: true });
  requestAnimationFrame(() => shells.forEach(syncShell));
}
