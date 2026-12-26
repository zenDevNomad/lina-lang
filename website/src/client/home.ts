import { copy } from "./feedback";

const root = document.documentElement;
const all = <T extends HTMLElement>(selector: string, within: ParentNode = document) => [...within.querySelectorAll<T>(selector)];
const one = <T extends HTMLElement>(selector: string, within: ParentNode = document) => within.querySelector<T>(selector)!;
const calm = matchMedia("(prefers-reduced-motion: reduce)");

one("#copy-install").addEventListener("click", () => copy(one(".install code").textContent!));

type Move = { from?: string; via: string; to?: string; refuse?: string };

/** One example: lines between its panes show where the values of each step come from and go to. */
function example(box: HTMLElement) {
  const route: Move[][] = JSON.parse(box.dataset.route!);
  const panes = one(".panes",box), svg = panes.querySelector("svg")!;
  const [input,script,output] = all(".pane",panes);
  const notes = all<HTMLButtonElement>(".notes button",box);
  const mark = (id: string) => one(`[data-mark="${id}"]`,panes);
  const wires = route.map(() => svg.appendChild(document.createElementNS(svg.namespaceURI!,"g")));

  function draw() {
    const frame = panes.getBoundingClientRect();
    const [left,middle,right] = [input,script,output].map(pane => pane.getBoundingClientRect());
    const height = (id: string) => { const { top, bottom } = mark(id).getBoundingClientRect(); return (top+bottom)/2-frame.top; };
    route.forEach((moves,i) => {
      const lines = new Set<string>();
      const line = (from: string, to: string, start: DOMRect, end: DOMRect, order: string) => {
        const [x1,y1,x2,y2] = [start.right-frame.left,height(from),end.left-frame.left,height(to)], bend = (x2-x1)*.55;
        const d = `M${x1} ${y1}C${x1+bend} ${y1} ${x2-bend} ${y2} ${x2} ${y2}`;
        lines.add(`<path d="${d}"/><path class="flow ${order}" pathLength="1" d="${d}"/><circle cx="${x1}" cy="${y1}" r="3"/><circle cx="${x2}" cy="${y2}" r="3"/>`);
      };
      for (const { from, via, to } of moves) {
        if (from) line(from,via,left,middle,"");
        if (to) line(via,to,middle,right,from ? "second" : "");
      }
      wires[i].innerHTML = [...lines].join("");
    });
  }

  function select(step: number) {
    const marks = new Set(route[step].flatMap(move => Object.values(move)));
    notes.forEach((note,i) => note.setAttribute("aria-pressed",String(i === step)));
    wires.forEach((wire,i) => wire.toggleAttribute("data-on",i === step));
    // The lines of this step lie above the others.
    svg.append(wires[step]);
    for (const item of all("[data-mark]",panes)) item.toggleAttribute("data-on",marks.has(item.dataset.mark!));
  }

  new ResizeObserver(draw).observe(panes);
  document.fonts.ready.then(draw);
  return { box, notes, select, steps: route.length };
}

const examples = all("[data-example]").map(example);
let timers: number[] = [];
const stop = () => { timers.forEach(clearTimeout); timers = []; };

/** Goes through the steps once. */
function play(item: (typeof examples)[number]) {
  stop();
  if (calm.matches) return item.select(item.steps-1);
  item.select(0);
  for (let i=1; i<item.steps; i++) timers.push(window.setTimeout(() => item.select(i),i*1500));
}

for (const item of examples) item.notes.forEach((note,i) => {
  const choose = () => { stop(); item.select(i); };
  note.addEventListener("click",choose);
  note.addEventListener("pointerenter",event => { if (event.pointerType === "mouse") choose(); });
});
const choices = all<HTMLButtonElement>("[data-choice]");
for (const button of choices) button.addEventListener("click", () => {
  for (const option of choices) option.setAttribute("aria-pressed",String(option === button));
  for (const { box } of examples) box.hidden = box.dataset.example !== button.dataset.choice;
  const item = examples.find(({box}) => !box.hidden)!;
  for (const name of ["from","to"]) one(`[data-label="${name}"]`).textContent = item.box.dataset[name]!;
  shapes = item.box.dataset.shapes!;
  still.src = `${machine.dataset.pictures}${shapes}.webp`;
  if (film) { load(); update(); }
  play(item);
});

const formats = all<HTMLButtonElement>("[data-format]"), views = all("[data-view],[data-shape]");
for (const button of formats) {
  const show = () => {
    for (const item of formats) item.setAttribute("aria-pressed",String(item === button));
    for (const view of views) view.toggleAttribute("data-shown",(view.dataset.view ?? view.dataset.shape) === button.dataset.format);
  };
  button.addEventListener("click",show);
  button.addEventListener("pointerenter",event => { if (event.pointerType === "mouse") show(); });
}

// The machine: a film that runs while it is on the screen, until someone pauses it.
const machine = one("#machine"), still = one<HTMLImageElement>("img",machine), pause = one("#pause");
let shapes = examples[0].box.dataset.shapes!, film: HTMLVideoElement | undefined;
let running = !calm.matches, visible = false, push = 0;
function load() {
  const theme = root.dataset.theme === "dark" ? "dark" : "light";
  film?.remove();
  const own = film = Object.assign(document.createElement("video"),{ muted:true, playsInline:true, loop:true, preload:"auto", src:`${machine.dataset.pictures}${shapes}-${theme}.mp4` });
  own.addEventListener("playing",() => { own.dataset.ready = ""; });
  still.after(own);
}
function update() {
  pause.toggleAttribute("data-paused",!running);
  pause.title = running ? "Pause the machine" : "Run the machine";
  pause.setAttribute("aria-label",pause.title);
  if (!running || !visible) return film?.pause();
  if (!film) load();
  // Phones that save power only play films after a tap.
  film!.play().catch((error: Error) => { if (error.name === "NotAllowedError") { running = false; update(); } });
}
pause.addEventListener("click",() => { running = !running; update(); });
machine.addEventListener("click",() => {
  running = true;
  update();
  if (!film) return;
  // Safari drops most frames above twice the speed.
  film.playbackRate = 2;
  clearTimeout(push);
  push = window.setTimeout(() => { film!.playbackRate = 1; },2500);
});
const start = () => new IntersectionObserver(entries => { visible = entries.at(-1)!.isIntersecting; update(); }).observe(machine);
if (document.readyState === "complete") start(); else addEventListener("load",start,{once:true});
// Browsers pause films in hidden tabs, and not all of them go on by themselves.
document.addEventListener("visibilitychange",() => { if (!document.hidden) update(); });
new MutationObserver(() => { if (film) { load(); update(); } }).observe(root,{attributeFilter:["data-theme"]});

play(examples[0]);

// The benchmark takes as long as it took: one second on the page is one second of the measurement.
const speeds = one("#speed .speed");
function race() {
  for (const row of all("tr[data-ms]",speeds)) {
    for (const running of row.getAnimations({subtree:true})) running.cancel();
    const bar = one("i",row), width = bar.getBoundingClientRect().width, duration = Number(row.dataset.ms);
    bar.animate({ width:["0px",`${width}px`] },{ duration });
    row.querySelector("svg")!.animate({ rotate:["0turn",`${width/(Math.PI*20)}turn`] },{ duration });
    one("span",row).animate({ opacity:[0,0,1], offset:[0,.99,1] },{ duration:duration+120 });
  }
}
one("#replay").addEventListener("click",race);
if (!calm.matches) new IntersectionObserver(([entry],observer) => {
  if (!entry.isIntersecting) return;
  observer.disconnect();
  race();
},{threshold:.6}).observe(speeds);
