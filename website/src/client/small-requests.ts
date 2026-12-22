import { metrics, type ChartData, type Metric, type Point, type Series } from "../lib/small-requests";

const study = document.querySelector<HTMLElement>("section#small-requests");
if (study) setup(study);

function setup(root: HTMLElement) {
  const get = <T extends Element = HTMLElement>(id: string) => root.querySelector<T>("#request-" + id)!;
  const { rounds, rows }: ChartData = JSON.parse(get("data").textContent!);
  const input = get<HTMLSelectElement>("input");
  const slider = get<HTMLInputElement>("range");
  const plot = get<SVGSVGElement>("plot");
  const baseline = root.querySelector<HTMLInputElement>("#request-baseline");
  const visibleSeries = (): Series[] => baseline?.checked ? ["lina", "peer", "earlier"] : ["lina", "peer"];
  const buttons = root.querySelectorAll<HTMLButtonElement>("[data-request-metric]");
  const jumps = root.querySelectorAll<HTMLButtonElement>("[data-clients]");
  const examples = root.querySelectorAll<HTMLButtonElement>("[data-value]");
  const originalIntro = get("task").textContent!;
  const params = new URLSearchParams(location.search);
  const clients = params.get("clients");
  const requested = params.get("stat");
  if (clients && [...input.options].some(option => option.value === clients)) input.value = clients;
  if (params.has("sample")) input.value = "values";
  if (baseline) baseline.checked = params.get("baseline") === "1";
  let metric: Metric = requested && Object.hasOwn(metrics, requested) ? requested as Metric : "perSecond";
  let points: Point[] = [];
  let selected = 0;
  let chart: ReturnType<typeof draw>;

  // Only deliberate choices belong in a shared link. Moving the pointer just previews a point.
  function shareSelection() {
    const url = new URL(location.href);
    const point = points[selected];
    const query = url.searchParams;
    query.set("stat", metric);
    if (point.orders === null) {
      query.delete("clients");
      query.delete("orders");
      query.set("sample", point.label);
    } else {
      query.delete("sample");
      query.set("clients", input.value);
      query.set("orders", String(point.orders));
    }
    if (baseline?.checked) query.set("baseline", "1");
    else query.delete("baseline");
    url.hash = root.id;
    history.replaceState(null, "", url);
  }

  function select(index: number) {
    selected = index;
    const point = points[index];
    const { label, minBytes, maxBytes } = point;
    const stats = point.stats[metric];
    slider.value = String(point.orders ?? index + 1);
    slider.setAttribute("aria-valuetext", label);
    get("name").textContent = label;
    const bytes = minBytes === maxBytes ? String(minBytes) : minBytes.toLocaleString("en-US") + "–" + maxBytes.toLocaleString("en-US");
    get("bytes").textContent = bytes + (maxBytes === 1 ? " byte" : " bytes");
    const format = (value: number) => metric === "perSecond" ? Math.round(value).toLocaleString("en-US") : value.toFixed(1);
    get("lina").textContent = format(stats.lina);
    get("peer").textContent = format(stats.peer);
    const percent = 100 * (stats.lina / stats.peer - 1);
    const delta = get("delta");
    delta.textContent = signedPercent(percent);
    if (baseline && stats.earlier !== undefined) {
      get("earlier-row").hidden = !baseline.checked;
      if (baseline.checked) {
        get("earlier").textContent = format(stats.earlier);
        get("change").textContent = signedPercent(100 * (stats.earlier / stats.lina - 1));
      }
    }
    const comparison = Math.abs(percent) < .05 ? "within 0.1% of"
      : Math.abs(percent).toFixed(1) + "% " + (percent > 0 ? "higher than" : "lower than");
    const peer = root.dataset.peer!;
    get("summary").textContent = "Lina’s " + metrics[metric].subject + " was " + comparison +
      " " + peer + "’s across " + rounds + " rounds (median).";
    if (point.orders !== null) {
      get("size").textContent = point.label;
      for (const button of jumps) {
        const row = rows.find(row => row.clients === Number(button.dataset.clients) && row.orders === point.orders);
        button.disabled = !row;
        const pair = row?.stats[metric];
        button.querySelector("strong")!.textContent = pair ? signedPercent(100 * (pair.lina / pair.peer - 1)) : "—";
      }
    }
    chart.highlight(index);
  }

  function update() {
    const values = input.value === "values";
    const current = points[selected];
    points = rows.filter(row => values ? row.orders === null : row.orders !== null && row.clients === Number(input.value));
    const previous = current?.orders;
    const next = values ? (current?.orders === null ? selected : 0) : nearest(points.map(p => p.orders!), previous ?? 1);
    slider.max = String(points.at(-1)!.orders ?? points.length);
    for (const button of buttons) button.setAttribute("aria-pressed", String(button.dataset.requestMetric === metric));
    get("unit").textContent = metrics[metric].unit + (metric === "perSecond" ? " · higher is better" : " · lower is better");
    get("axis").textContent = values ? "JSON input" : "Orders per request";
    plot.setAttribute("aria-label", get("unit").textContent + " for " + input.selectedOptions[0].text +
      ". Use the slider to inspect each measured input.");
    get("task").textContent = values
      ? "These flows transform one JSON value at a time. The single order is an object, so it skips the array filter and always returns a result."
      : metric === "perSecond" ? originalIntro
      : metric === "peakMiB" ? "Peak resident memory includes the JVM and all native worker processes. Each engine runs separately."
      : "Each client waits for a complete response. The " + metrics[metric].label + " shows the time by which " +
        metric.slice(1) + "% of requests finished.";
    get("clients").hidden = values;
    get("examples").hidden = !values;
    get("metric").textContent = metrics[metric].subject;
    chart = draw(plot, points, metric, visibleSeries());
    select(next);
  }

  function commitSettings() {
    update();
    shareSelection();
  }

  for (const button of buttons) button.onclick = () => {
    metric = button.dataset.requestMetric as Metric;
    commitSettings();
  };
  for (const button of jumps) button.onclick = () => {
    input.value = button.dataset.clients!;
    commitSettings();
    slider.focus({ preventScroll: true });
    plot.parentElement!.scrollIntoView({ block: "nearest" });
  };
  for (const button of examples) button.onclick = () => {
    select(Number(button.dataset.value));
    shareSelection();
    slider.focus({ preventScroll: true });
    plot.parentElement!.scrollIntoView({ block: "nearest" });
  };
  baseline?.addEventListener("change", commitSettings);
  input.onchange = commitSettings;
  slider.onchange = shareSelection;
  // The axis is numeric. Snap to real measurements, including across gaps such as 10 → 15.
  slider.oninput = () => select(nearest(points.map((p, i) => p.orders ?? i + 1), slider.valueAsNumber));
  slider.onkeydown = event => {
    if (!["ArrowRight", "ArrowUp", "ArrowLeft", "ArrowDown"].includes(event.key)) return;
    event.preventDefault();
    const change = event.key === "ArrowRight" || event.key === "ArrowUp" ? 1 : -1;
    select(Math.min(points.length - 1, Math.max(0, selected + change)));
    shareSelection();
  };
  function choose(event: MouseEvent) {
    const index = chart.nearestPoint(event.clientX - plot.getBoundingClientRect().left);
    if (selected !== index) select(index);
  }
  plot.onpointermove = event => { if (event.pointerType === "mouse" || event.buttons) choose(event); };
  plot.onclick = event => { choose(event); shareSelection(); };
  update();
  const linkedPoint = points.findIndex(p => p.orders === null
    ? p.label === params.get("sample")
    : p.orders === Number(params.get("orders")));
  if (linkedPoint >= 0) select(linkedPoint);
  new ResizeObserver(() => {
    chart = draw(plot, points, metric, visibleSeries());
    chart.highlight(selected);
  }).observe(plot);
}

function signedPercent(value: number) {
  return Math.abs(value) < .05 ? "Within 0.1%" : (value > 0 ? "+" : "") + value.toFixed(1) + "%";
}

function nearest(values: number[], value: number) {
  return values.reduce((best, n, i) => Math.abs(n - value) < Math.abs(values[best] - value) ? i : best, 0);
}

function draw(plot: SVGSVGElement, points: Point[], metric: Metric, series: Series[]) {
  const width = plot.clientWidth;
  const height = plot.clientHeight;
  const bars = points[0].orders === null;
  const rate = metric === "perSecond";
  const left = rate ? 43 : 36;
  const right = width - 12;
  const bottom = height - 27;
  const values = points.flatMap(p => series.map(key => p.stats[metric][key]!));
  const min = bars ? 0 : Math.min(...values);
  const max = Math.max(...values);
  const raw = (max - min || 1) / 4;
  const unit = 10 ** Math.floor(Math.log10(raw));
  const step = unit * [1, 1.5, 2, 2.5, 3, 4, 5, 6, 8, 10].find(v => v * unit >= raw)!;
  const low = Math.floor(min / step) * step;
  const high = Math.ceil(max / step) * step;
  const y = (v: number) => bottom - (v - low) * (bottom - 14) / (high - low);
  const domain = points.at(-1)!.orders! - points[0].orders!;
  const xs = points.map((p, i) => left + (right - left) *
    (bars ? (i + .5) / points.length : (p.orders! - points[0].orders!) / domain));
  const nearestPoint = (px: number) => nearest(xs, px);
  plot.replaceChildren();

  function svg(tag: string, attrs: Record<string, number | string> = {}, parent: Element = plot) {
    const node = document.createElementNS("http://www.w3.org/2000/svg", tag);
    for (const [k, v] of Object.entries(attrs)) node.setAttribute(k, String(v));
    parent.append(node);
    return node;
  }
  function mark(key: Series, index: number, radius: number, parent: Element = plot) {
    const cx = xs[index], cy = y(points[index].stats[metric][key]!);
    const style = { class: "request-" + key, fill: "currentColor" };
    if (key === "peer") svg("rect", { ...style, x: cx-radius, y: cy-radius, width: radius*2, height: radius*2, rx: 1 }, parent);
    else svg("circle", { ...style, cx, cy, r: radius }, parent);
  }

  for (let v = low; v <= high + .001; v += step) {
    svg("line", { class: "request-grid", x1: left, x2: right, y1: y(v), y2: y(v) });
    svg("text", { x: left - 8, y: y(v) + 4, "text-anchor": "end" }).textContent = rate ? v/1000 + "k" : String(v);
  }
  if (bars) {
    const bar = Math.min(34, (right - left) / (points.length * (series.length + 1.5)));
    const groups = points.map((point, index) => {
      const group = svg("g");
      series.forEach((key, j) => {
        const top = y(point.stats[metric][key]!);
        svg("rect", { class: "request-" + key, x: xs[index] + (j - (series.length - 1) / 2) * (bar + 3) - bar/2, y: top,
          width: bar, height: bottom-top, rx: 2, fill: "currentColor" }, group);
      });
      svg("text", { x: xs[index], y: height - 5, "text-anchor": "middle" }).textContent =
        width < 410 ? ["Digit", "Item", "Order"][index] : point.label;
      return group;
    });
    return { nearestPoint, highlight: (i: number) => groups.forEach((g, j) => g.setAttribute("opacity", i === j ? "1" : ".58")) };
  }

  let previous = -Infinity;
  points.forEach((p, i) => {
    if (i !== xs.length-1 && (xs[i] - previous < 22 || right - xs[i] < 22)) return;
    svg("text", { x: xs[i], y: height - 5, "text-anchor": "middle" }).textContent = String(p.orders);
    previous = xs[i];
  });
  const guide = svg("line", { class: "request-guide", y1: 14, y2: bottom });
  for (const key of [...series].reverse()) {
    const path = points.map((point, i) => xs[i] + "," + y(point.stats[metric][key]!)).join(" ");
    svg("polyline", { class: "request-" + key, points: path });
    points.forEach((_, i) => mark(key, i, 2.8));
  }
  const focus = svg("g", { class: "request-focus" });
  return { nearestPoint, highlight(index: number) {
    guide.setAttribute("x1", String(xs[index]));
    guide.setAttribute("x2", String(xs[index]));
    focus.replaceChildren();
    for (const key of series) mark(key, index, 5, focus);
  }};
}
