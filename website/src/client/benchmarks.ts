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
  sharedJvm?: boolean;
  color: string;
  darkColor: string;
}

interface Workload {
  id: string;
  name: string;
  category: string;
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

const payloadEl = document.getElementById("bench-data");
if (payloadEl?.textContent) {
  const data: BenchData = JSON.parse(payloadEl.textContent);
  const engineMap = new Map(data.engines.map(e => [e.id, e]));

  let activeCategory = "All";
  let activeScope: "all" | "cli" | "warm" = "cli";
  let activeWorkloadId = "json-filter";
  let activeMetric: "time" | "rss" | "throughput" = "time";
  let activeScale: "linear" | "log" = "linear";
  let compareEngineId = "dataweave";
  let scalingMetric: "time" | "rss" = "time";
  let matrixMetric: "time" | "rss" = "time";
  const hiddenSeries = new Set<string>(["yq"]);

  const isDark = () => document.documentElement.dataset.theme === "dark";
  const engineColor = (engine: Engine) => (isDark() ? engine.darkColor : engine.color);
  const isMuleEngine = (engine: Engine) => Boolean(engine.sharedJvm);

  const fmtMs = (ms: number) => (ms >= 1000 ? `${(ms / 1000).toFixed(2)} s` : `${ms.toFixed(ms < 2 ? 2 : 1)} ms`);
  const fmtRss = (mib: number | null) =>
    mib === null ? "Shared JVM" : mib >= 1024 ? `${(mib / 1024).toFixed(2)} GiB` : `${mib.toFixed(1)} MiB`;
  const fmtThroughput = (mib: number, ms: number) =>
    mib > 0 && ms > 0 ? `${(mib / (ms / 1000)).toFixed(1)} MiB/s` : "—";

  // Elements
  const catButtons = [...document.querySelectorAll<HTMLButtonElement>("[data-category]")];
  const scopeButtons = [...document.querySelectorAll<HTMLButtonElement>("[data-scope]")];
  const workloadTabs = [...document.querySelectorAll<HTMLButtonElement>("[data-workload]")];
  const metricButtons = [...document.querySelectorAll<HTMLButtonElement>("[data-metric]")];
  const scaleButtons = [...document.querySelectorAll<HTMLButtonElement>("[data-scale]")];
  const scalingMetricButtons = [...document.querySelectorAll<HTMLButtonElement>("[data-scaling-metric]")];
  const matrixMetricButtons = [...document.querySelectorAll<HTMLButtonElement>("[data-matrix-metric]")];
  const legendButtons = [...document.querySelectorAll<HTMLButtonElement>("[data-series]")];

  const titleEl = document.getElementById("exp-title")!;
  const descEl = document.getElementById("exp-desc")!;
  const formatPill = document.getElementById("exp-format")!;
  const sizePill = document.getElementById("exp-size")!;
  const barsEl = document.getElementById("exp-bars")!;
  const outlierEl = document.getElementById("exp-outlier")!;
  const unsupportedEl = document.getElementById("exp-unsupported")!;
  const compareTabsEl = document.getElementById("compare-tabs")!;
  const linaLabelEl = document.getElementById("code-lina-label")!;
  const linaCodeEl = document.getElementById("code-lina")!;
  const otherLabelEl = document.getElementById("code-other-label")!;
  const otherCodeEl = document.getElementById("code-other")!;
  const scalingSvg = document.getElementById("scaling-svg")!;
  const scalingReadout = document.getElementById("scaling-readout")!;
  const matrixBody = document.getElementById("matrix-body")!;

  function activeWorkload(): Workload {
    return data.workloads.find(w => w.id === activeWorkloadId) ?? data.workloads[0];
  }

  function matchesScope(engine: Engine): boolean {
    if (activeScope === "cli") return !isMuleEngine(engine);
    if (activeScope === "warm") return isMuleEngine(engine);
    return true;
  }

  function renderCategoryFilter() {
    if (activeScope === "warm" && activeCategory === "Startup") activeCategory = "All";
    catButtons.forEach(btn => {
      const disabled = activeScope === "warm" && btn.dataset.category === "Startup";
      btn.disabled = disabled;
      btn.setAttribute("aria-pressed", String(btn.dataset.category === activeCategory));
    });
    scopeButtons.forEach(btn => {
      btn.setAttribute("aria-pressed", String(btn.dataset.scope === activeScope));
    });
    let activeVisible = false;
    workloadTabs.forEach(tab => {
      const isStartup = tab.dataset.workload === "startup";
      const visible =
        (activeCategory === "All" || tab.dataset.workloadCategory === activeCategory) &&
        !(activeScope === "warm" && isStartup);
      tab.hidden = !visible;
      if (visible && tab.dataset.workload === activeWorkloadId) activeVisible = true;
    });
    if (!activeVisible) {
      const first = workloadTabs.find(t => !t.hidden);
      if (first?.dataset.workload) activeWorkloadId = first.dataset.workload;
    }
    workloadTabs.forEach(tab => {
      tab.setAttribute("aria-pressed", String(tab.dataset.workload === activeWorkloadId));
    });
  }

  function renderExplorer() {
    const w = activeWorkload();
    document.getElementById("cli-ratios")!.hidden = activeScope === "warm" || activeMetric !== "time" || w.id === "startup";
    titleEl.textContent = w.name;
    descEl.textContent = w.description;
    formatPill.textContent = `${w.inputFormat} → ${w.outputFormat}`;
    sizePill.textContent = w.inputLabel;

    // Disable throughput for startup (0 MiB), and Peak RAM for Mule-only scope (shared JVM)
    const tpBtn = metricButtons.find(b => b.dataset.metric === "throughput");
    if (tpBtn) {
      tpBtn.disabled = w.inputMib <= 0;
      if (w.inputMib <= 0 && activeMetric === "throughput") activeMetric = "time";
    }
    const rssBtn = metricButtons.find(b => b.dataset.metric === "rss");
    if (rssBtn) {
      rssBtn.disabled = activeScope === "warm";
      if (activeScope === "warm" && activeMetric === "rss") activeMetric = "time";
    }
    metricButtons.forEach(b => b.setAttribute("aria-pressed", String(b.dataset.metric === activeMetric)));
    scaleButtons.forEach(b => b.setAttribute("aria-pressed", String(b.dataset.scale === activeScale)));

    const entries = Object.entries(w.results)
      .map(([id, stats]) => ({ id, engine: engineMap.get(id)!, stats }))
      .filter(({ engine, stats }) => {
        if (!engine || !matchesScope(engine)) return false;
        if (activeMetric === "rss" && stats.rssMib === null) return false;
        return true;
      })
      .map(({ id, engine, stats }) => ({
        id,
        engine,
        stats,
        val:
          activeMetric === "time"
            ? stats.medianMs
            : activeMetric === "rss"
              ? (stats.rssMib ?? 0)
              : w.inputMib / (stats.medianMs / 1000),
      }));

    entries.sort((a, b) => {
      const byRuntime = Number(isMuleEngine(a.engine)) - Number(isMuleEngine(b.engine));
      return byRuntime || (activeMetric === "throughput" ? b.val - a.val : a.val - b.val);
    });

    const maxVal = Math.max(...entries.map(e => e.val), 1);
    const minVal = Math.min(...entries.map(e => e.val));
    outlierEl.hidden = activeScale !== "linear" || activeMetric !== "time" || maxVal / minVal <= 25;
    outlierEl.textContent = "The times span more than 25×. Switch to Log to see the shorter bars in detail.";

    const logMax = Math.log10(maxVal + 1);
    barsEl.innerHTML = "";
    for (const item of entries) {
      const pct =
        activeScale === "log"
          ? Math.max(4, (Math.log10(item.val + 1) / Math.max(logMax, 0.01)) * 100)
          : Math.max(2, (item.val / maxVal) * 100);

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

      const baselineId = isMuleEngine(item.engine) ? "mule-lina" : "lina";
      const baseline = entries.find(e => e.id === baselineId)!;
      const ratio = item.val / baseline.val;
      const detail = item.id === baselineId ? "Baseline" : `${ratio.toFixed(ratio < 2 ? 2 : 1)}×`;
      const relHtml = `${detail} · ${secondaryDetail}`;
      const isHighlight = item.id === "lina" || item.id === "mule-lina";
      const row = document.createElement("div");
      row.className = `bar-row${isHighlight ? " is-lina" : ""}`;
      const col = engineColor(item.engine);
      row.innerHTML = `
        <div class="bar-engine">
          <span class="bar-engine-name"><span class="engine-dot" style="background:${col}"></span>${item.engine.name}</span>
          <span class="bar-engine-rt">${item.engine.runtime}</span>
        </div>
        <div class="bar-track" role="img" aria-label="${item.engine.name}: ${primary}">
          <div class="bar-fill" style="width:${pct.toFixed(2)}%;background:${col}"></div>
        </div>
        <div class="bar-nums">
          <span class="bar-primary">${primary}</span>
          <span class="bar-secondary">${relHtml}</span>
        </div>
      `;
      barsEl.appendChild(row);
    }

    // Unsupported / omitted engines note
    const scopedEngines = data.engines.filter(matchesScope);
    const missing = scopedEngines.filter(e => {
      const st = w.results[e.id];
      if (!st) return true;
      if (activeMetric === "rss" && st.rssMib === null) return true;
      return false;
    });
    if (missing.length) {
      unsupportedEl.hidden = false;
      unsupportedEl.innerHTML = `<span>No measurement for this selection</span>${missing.map(e => `<span class="unsupported-chip">${e.name}</span>`).join("")}`;
    } else {
      unsupportedEl.hidden = true;
    }

    const others = scopedEngines
      .map(e => e.id)
      .filter(id => id !== "lina" && id !== "mule-lina" && w.scripts[id]);
    if (!others.includes(compareEngineId)) compareEngineId = others[0];
    compareTabsEl.innerHTML = "";
    for (const id of others) {
      const eng = engineMap.get(id);
      if (!eng) continue;
      const btn = document.createElement("button");
      btn.type = "button";
      btn.dataset.engine = id;
      btn.textContent = eng.name;
      btn.setAttribute("aria-pressed", String(id === compareEngineId));
      btn.addEventListener("click", () => {
        compareEngineId = id;
        renderCodePair(w);
      });
      compareTabsEl.appendChild(btn);
    }
    renderCodePair(w);
  }

  function renderCodePair(w: Workload) {
    compareTabsEl.querySelectorAll("button").forEach(btn => {
      btn.setAttribute("aria-pressed", String(btn.dataset.engine === compareEngineId));
    });
    const other = engineMap.get(compareEngineId)!;
    const lina = engineMap.get(isMuleEngine(other) ? "mule-lina" : "lina")!;
    linaLabelEl.textContent = `${lina.name} · ${lina.version}`;
    linaCodeEl.textContent = w.scripts[lina.id];
    otherLabelEl.textContent = `${other.name} · ${other.version}`;
    otherCodeEl.textContent = w.scripts[other.id];
  }

  function renderScaling() {
    scalingMetricButtons.forEach(b =>
      b.setAttribute("aria-pressed", String(b.dataset.scalingMetric === scalingMetric))
    );
    const eligible = legendButtons.filter(b => scalingMetric === "time" || !engineMap.get(b.dataset.series!)?.sharedJvm);
    if (eligible.every(b => hiddenSeries.has(b.dataset.series!))) hiddenSeries.delete("lina");
    const seriesIds = eligible.map(b => b.dataset.series!).filter(id => !hiddenSeries.has(id));
    legendButtons.forEach(b => {
      const visible = seriesIds.includes(b.dataset.series!);
      b.disabled = !eligible.includes(b) || (visible && seriesIds.length === 1);
      b.setAttribute("aria-pressed", String(visible));
    });
    const W = 760;
    const H = 310;
    const pad = { top: 20, right: 28, bottom: 44, left: 68 };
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

    for (const id of seriesIds) {
      const eng = engineMap.get(id)!;
      const col = engineColor(eng);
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
      const dash = eng.sharedJvm ? ` stroke-dasharray="6 4"` : "";
      svg += `<path class="series-line" d="${d}" stroke="${col}"${dash}/>`;
      for (const p of pts) {
        const valText = scalingMetric === "time" ? fmtMs(p.v) : fmtRss(p.v);
        const memNote = p.st.rssMib === null ? "warm Mule 4 JVM" : fmtRss(p.st.rssMib);
        const info = `${eng.name} at ${p.pt.rows.toLocaleString()} orders (${p.pt.inputMib} MiB): ${fmtMs(p.st.medianMs)} · ${memNote}`;
        svg += `<circle class="series-point" cx="${p.x.toFixed(1)}" cy="${p.y.toFixed(1)}" r="${id === "lina" || id === "mule-lina" ? 5.5 : 4.5}" fill="${col}" tabindex="0" role="img" aria-label="${info}" data-info="${info}"><title>${eng.name}: ${valText}</title></circle>`;
      }
    }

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
    const cli = data.engines.filter(engine => !isMuleEngine(engine));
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

  // Wire controls
  catButtons.forEach(btn =>
    btn.addEventListener("click", () => {
      activeCategory = btn.dataset.category!;
      renderCategoryFilter();
      renderExplorer();
    })
  );
  scopeButtons.forEach(btn =>
    btn.addEventListener("click", () => {
      activeScope = btn.dataset.scope as "all" | "cli" | "warm";
      renderCategoryFilter();
      renderExplorer();
    })
  );
  workloadTabs.forEach(tab =>
    tab.addEventListener("click", () => {
      activeWorkloadId = tab.dataset.workload!;
      renderCategoryFilter();
      renderExplorer();
    })
  );
  metricButtons.forEach(btn =>
    btn.addEventListener("click", () => {
      activeMetric = btn.dataset.metric as "time" | "rss" | "throughput";
      renderExplorer();
    })
  );
  scaleButtons.forEach(btn =>
    btn.addEventListener("click", () => {
      activeScale = btn.dataset.scale as "linear" | "log";
      renderExplorer();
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

  // Re-render colors on theme switch
  new MutationObserver(() => {
    renderExplorer();
    renderScaling();
  }).observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });

  renderCategoryFilter();
  renderExplorer();
  renderScaling();
  renderMatrix();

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
