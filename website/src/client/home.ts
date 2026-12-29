import { copy } from "./feedback";
import { start } from "./hero";
import { Engine } from "./engine";
import { pack, workspace } from "../lib/workspace.mjs";

const all = <T extends HTMLElement>(selector: string, within: ParentNode = document) => [...within.querySelectorAll<T>(selector)];
const one = <T extends HTMLElement>(selector: string, within: ParentNode = document) => within.querySelector<T>(selector)!;
const calm = matchMedia("(prefers-reduced-motion: reduce)");
const press = (buttons: HTMLElement[], chosen: HTMLElement) => buttons.forEach(button => button.setAttribute("aria-pressed",String(button === chosen)));
/** Calls `begin` once, when enough of the element is on the screen. */
function arrival(element: Element, threshold: number, begin: () => void) {
  new IntersectionObserver((entries,observer) => {
    if (!entries.at(-1)!.isIntersecting) return;
    observer.disconnect();
    begin();
  },{threshold}).observe(element);
}

one("#copy-install").addEventListener("click", () => copy(one(".install code").textContent!));
if (document.readyState === "complete") start(); else addEventListener("load",start,{once:true});

// Engine starts its worker and fetches WebAssembly only on the first run.
function localDemo(form: HTMLFormElement) {
  const engine = new Engine();
  const script = one<HTMLInputElement>("input",form);
  const run = one<HTMLButtonElement>("button",form);
  const studio = one<HTMLAnchorElement>("a",form);
  const result = one("#local-result",form);
  run.disabled = false;
  script.addEventListener("input", () => {
    engine.cancel();
    result.textContent = "";
    studio.hash = pack(workspace(script.value));
  });
  form.addEventListener("submit", async event => {
    event.preventDefault();
    run.disabled = true;
    result.textContent = "Running…";
    const response = await engine.evaluate(workspace(script.value));
    run.disabled = false;
    if (response) result.textContent = response.ok ? response.output ?? "Binary output" : response.error.message;
  });
}
localDemo(one("#wasm-demo"));
one("#copy-command").addEventListener("click", () => copy(one("#local-command").textContent!));

// ---------- The examples: values travel from the input through the script into the output ----------

type Move = { from?: string; via: string; to?: string; refuse?: string };
const STEP = 2600;

function example(box: HTMLElement) {
  const route: Move[][] = JSON.parse(box.dataset.route!);
  const panes = one(".panes",box), svg = panes.querySelector("svg")!;
  const [input,script,output] = all(".sheet",panes);
  const notes = all<HTMLButtonElement>(".notes button",box);
  const mark = (id: string) => one(`[data-mark="${id}"]`,panes);
  const wires = route.map(() => svg.appendChild(document.createElementNS(svg.namespaceURI!,"g")));
  type Way = { path: string; text: string; second: boolean; ends: number[][] };
  let ways: Way[][] = route.map(() => []);

  function draw() {
    const frame = panes.getBoundingClientRect();
    const [left,middle,right] = [input,script,output].map(pane => pane.getBoundingClientRect());
    const height = (id: string) => { const { top, bottom } = mark(id).getBoundingClientRect(); return (top+bottom)/2-frame.top; };
    ways = route.map((moves,i) => {
      const lines = new Map<string,Way>();
      const line = (from: string, to: string, start: DOMRect, end: DOMRect, second: boolean) => {
        const [x1,y1,x2,y2] = [start.right-frame.left,height(from),end.left-frame.left,height(to)], bend = (x2-x1)*.55;
        const path = `M${x1} ${y1}C${x1+bend} ${y1} ${x2-bend} ${y2} ${x2} ${y2}`;
        lines.set(path,{ path, second, text:mark(second ? to : from).textContent!, ends:[[x1,y1],[x2,y2]] });
      };
      for (const { from, via, to } of moves) {
        if (from) line(from,via,left,middle,false);
        if (to) line(via,to,middle,right,Boolean(from));
      }
      wires[i].innerHTML = [...lines.values()].map(({ path, second, ends }) =>
        `<path d="${path}"/><path class="flow ${second ? "second" : ""}" pathLength="1" d="${path}"/>`+ends.map(([x,y]) => `<circle cx="${x}" cy="${y}" r="3"/>`).join("")).join("");
      return [...lines.values()];
    });
  }

  /** The values of a step, on their way along its lines. */
  function send(step: number) {
    for (const parcel of all(".parcel",panes)) parcel.remove();
    if (calm.matches || !svg.clientWidth) return;
    for (const { path, text, second } of ways[step]) {
      const parcel = Object.assign(document.createElement("span"),{ className:"parcel", textContent:text, ariaHidden:"true" });
      parcel.style.offsetPath = `path("${path}")`;
      panes.append(parcel);
      parcel.animate({ offsetDistance:["0%","100%"], opacity:[0,1,1,0], offset:[0,.15,.85,1] },{ duration:620, delay:second ? 480 : 0, easing:"cubic-bezier(.5,0,.3,1)", fill:"both" })
        .finished.then(() => parcel.remove(),() => {});
    }
  }
  function select(step: number, playing = false) {
    const marks = new Set(route[step].flatMap(move => Object.values(move)));
    notes.forEach((note,i) => { note.setAttribute("aria-pressed",String(i === step)); note.toggleAttribute("data-playing",playing && i === step); });
    wires.forEach((wire,i) => wire.toggleAttribute("data-on",i === step));
    // The lines of this step lie above the others.
    svg.append(wires[step]);
    for (const item of all("[data-mark]",panes)) item.toggleAttribute("data-on",marks.has(item.dataset.mark!));
    send(step);
  }

  new ResizeObserver(draw).observe(panes);
  document.fonts.ready.then(draw);
  return { box, notes, select, steps: route.length };
}

const examples = all("[data-example]").map(example);
let timers: number[] = [], touched = false;
const stop = () => { timers.forEach(clearTimeout); timers = []; };

/** Goes through the steps once. */
function play(item: (typeof examples)[number]) {
  stop();
  if (calm.matches) return item.select(item.steps-1);
  item.select(0,true);
  for (let i=1; i<item.steps; i++) timers.push(window.setTimeout(() => item.select(i,i < item.steps-1),i*STEP));
}
for (const item of examples) item.notes.forEach((note,i) => {
  const choose = () => { touched = true; stop(); item.select(i); };
  note.addEventListener("click",choose);
  note.addEventListener("pointerenter",event => { if (event.pointerType === "mouse" && note.ariaPressed !== "true") choose(); });
});
const choices = all<HTMLButtonElement>("[data-choice]");
for (const button of choices) button.addEventListener("click", () => {
  touched = true;
  press(choices,button);
  for (const { box } of examples) box.hidden = box.dataset.example !== button.dataset.choice;
  play(examples.find(({box}) => !box.hidden)!);
});
examples[0].select(calm.matches ? examples[0].steps-1 : 0);
arrival(one("#example .panes"),.35,() => { if (!touched) play(examples[0]); });

// ---------- The formats: the values fly from one format to the next ----------

const formats = all<HTMLButtonElement>("[data-format]"), views = all("[data-view]"), board = one(".views");
let format = 0, chosen = false;
function show(next: number) {
  if (next === format) return;
  const places = new Map(all("[data-value]",views[format]).map(value => [value.dataset.value!,value.getBoundingClientRect()]));
  press(formats,formats[next]);
  views.forEach((view,i) => view.toggleAttribute("data-shown",i === next));
  format = next;
  for (const old of all(".flying",board)) old.remove();
  if (calm.matches) return;
  const frame = board.getBoundingClientRect();
  one(".sheet:last-child .code",views[next]).animate({ opacity:[0,0,1] },{ duration:520 });
  one(".code",views[next]).animate({ opacity:[0,1] },{ duration:320 });
  all("[data-value]",views[next]).forEach((value,i) => {
    const from = places.get(value.dataset.value!), to = value.getBoundingClientRect();
    if (!from) return;
    const flying = Object.assign(document.createElement("span"),{ className:"flying", textContent:value.textContent, ariaHidden:"true" });
    Object.assign(flying.style,{ left:`${to.left-frame.left}px`, top:`${to.top-frame.top}px`, height:`${to.height}px` });
    board.append(flying);
    flying.animate({ translate:[`${from.left-to.left}px ${from.top-to.top}px`,"0 0"] },{ duration:460, delay:i*18, easing:"cubic-bezier(.3,1,.4,1)", fill:"backwards" })
      .finished.then(() => flying.remove(),() => {});
  });
}
formats.forEach((button,i) => {
  const choose = () => { chosen = true; show(i); };
  button.addEventListener("click",choose);
  button.addEventListener("pointerenter",event => { if (event.pointerType === "mouse") choose(); });
});
// Until someone chooses a format, scrolling goes through the first ones.
addEventListener("scroll",() => {
  if (chosen || calm.matches) return;
  const way = 1-(board.getBoundingClientRect().top/innerHeight-.05)/.65;
  if (way > 0 && way < 1.2) show(Math.min(5,Math.floor(way*6)));
},{ passive:true });

// ---------- The check: two mistakes, and what the terminal says about them ----------

const check = one(".check"), steps = all<HTMLButtonElement>("[data-step]",check), logs = all("[data-log]",check), next = one("#next");
const names: string[] = JSON.parse(next.dataset.names!), texts = logs.map(log => [...log.childNodes].map(node => node.textContent!));
const spots = { script: one('[data-spot="script"]',check), data: one('[data-spot="data"]',check) };
let turn = 0;
const wait = (ms: number) => new Promise(done => setTimeout(done,ms));
/** Deletes what differs and types the new text. */
async function retype(spot: HTMLElement, text: string, mine: number) {
  if (calm.matches) spot.textContent = text;
  let same = 0;
  const old = spot.textContent!;
  while (old[same] === text[same] && same < text.length) same++;
  for (let i=old.length-1; i>=same && turn === mine; i--) { spot.textContent = old.slice(0,i); await wait(12); }
  for (let i=same+1; i<=text.length && turn === mine; i++) { spot.textContent = text.slice(0,i); await wait(26); }
}
/** Types the commands and shows their output after them. */
async function type(log: HTMLElement, parts: string[], mine: number) {
  const nodes = [...log.childNodes];
  nodes.forEach((node,i) => { node.textContent = calm.matches ? parts[i] : ""; });
  if (calm.matches) return;
  for (const [i,node] of nodes.entries()) {
    if (node.nodeName === "B") {
      for (let n=1; n<=parts[i].length; n++) { if (turn !== mine) return; node.textContent = parts[i].slice(0,n); await wait(13); }
      await wait(160);
    }
    if (turn !== mine) return;
    node.textContent = parts[i];
    if (node.nodeName === "SPAN") await wait(420);
  }
}
async function go(step: number) {
  const mine = ++turn;
  check.dataset.state = String(step);
  press(steps,steps[step]);
  logs.forEach((log,i) => log.toggleAttribute("data-shown",i === step));
  one("span",next).textContent = names[step];
  if (!calm.matches) logs[step].childNodes.forEach(node => { node.textContent = ""; });
  await Promise.all([
    retype(spots.script,step > 0 ? check.dataset.repair! : check.dataset.flaw!,mine),
    retype(spots.data,step > 1 ? "1" : '"one"',mine),
  ]);
  if (turn === mine) await type(logs[step],texts[step],mine);
}
steps.forEach((button,i) => button.addEventListener("click",() => go(i)));
next.addEventListener("click",() => go((Number(check.dataset.state)+1)%logs.length));
if (!calm.matches) arrival(one(".terminal",check),.6,() => { if (!turn) go(0); });

// ---------- The benchmark: one second on the page is one second of the measurement ----------

const cases = all("[data-case]"), jobs = all<HTMLButtonElement>("[data-run]");
const amount = (value: number, final: number) => value.toLocaleString("en-US",{ minimumFractionDigits:final < 100 ? 1 : 0, maximumFractionDigits:final < 100 ? 1 : 0 });
let running = 0;
function race(box: HTMLElement) {
  cancelAnimationFrame(running);
  const longest = Number(box.dataset.longest), rows = all("tr[data-ms]",box).map(row => ({ row, ms:Number(row.dataset.ms), time:one("[data-time]",row) }));
  for (const { row, ms } of rows) {
    const bar = one("i",row);
    for (const old of bar.getAnimations()) old.cancel();
    bar.animate({ width:["0px",`${bar.offsetWidth}px`] },{ duration:ms });
  }
  const begin = performance.now();
  function frame(now: number) {
    const gone = Math.max(now-begin,0);
    for (const { row, ms, time } of rows) {
      time.textContent = amount(Math.min(gone,ms),ms);
      row.toggleAttribute("data-running",gone < ms);
    }
    if (gone < longest) running = requestAnimationFrame(frame);
  }
  frame(begin);
}
const current = () => cases.find(box => !box.hidden)!;
for (const button of jobs) button.addEventListener("click",() => {
  press(jobs,button);
  for (const box of cases) box.hidden = box.dataset.case !== button.dataset.run;
  if (!calm.matches) race(current());
});
if (!calm.matches) arrival(one(".results table"),.8,() => race(current()));
