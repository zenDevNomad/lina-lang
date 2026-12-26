import type { Flight } from "./flight";
import { clips } from "./clips";
import { courier } from "./courier";
import { stops } from "./stops";

const root = document.documentElement;
const all = <T extends HTMLElement>(selector: string) => [...document.querySelectorAll<T>(selector)];
const one = <T extends HTMLElement>(selector: string) => document.querySelector<T>(selector)!;

// Example switch
const demos = all("[data-demo]");
const choices = all<HTMLButtonElement>("[data-choice]");
let active = demos[0];
for (const button of choices) {
  button.addEventListener("click", () => {
    for (const option of choices) option.setAttribute("aria-pressed", String(option === button));
    for (const item of demos) item.hidden = item.dataset.demo !== button.dataset.choice;
    active = demos.find(item => !item.hidden)!;
  });
}

// Formats
const proofs = all("[data-shape]");
const labels = all<HTMLAnchorElement>("[data-format]");
const delivery = stops(one(".stops"),[one(".formats-copy"),one(".rack"),one(".flight-plan")]);
let shown = "", hovered = "", step = 0;
function display() {
  const id = hovered || proofs[step].dataset.shape!;
  if (id === shown) return;
  shown = id;
  const label = labels.find(item => item.dataset.format === id)!;
  for (const item of labels) item.toggleAttribute("data-current", item === label);
  for (const item of proofs) item.toggleAttribute("data-shown",item.dataset.shape === id);
  delivery.show(id);
}
for (const label of labels) {
  const enter = () => { hovered = label.dataset.format!; display(); };
  const leave = () => { hovered = ""; display(); };
  label.addEventListener("pointerenter", event => { if (event.pointerType !== "touch") enter(); });
  label.addEventListener("pointerleave", leave);
  label.addEventListener("focus", enter);
  label.addEventListener("blur", leave);
}
display();

/** Show the picture of the flight instead. */
function illustrate() { delete root.dataset.flight; }

/** The part of the screen that a section covers, from 0 to 1. */
const covered = (section: HTMLElement) => {
  const { top, bottom } = section.getBoundingClientRect();
  return Math.max(0,Math.min(bottom,innerHeight)-Math.max(top,0))/innerHeight;
};

/** Let the reader stop everything that moves. */
function control(flight: Pick<Flight,"pause">) {
  const hold = one<HTMLButtonElement>("#hold");
  hold.addEventListener("click", () => {
    const value = hold.getAttribute("aria-pressed") !== "true";
    flight.pause(value);
    root.toggleAttribute("data-held",value);
    hold.setAttribute("aria-pressed",String(value));
  });
}

/** Settles once the page is complete and idle, so that the flight never delays it. */
async function ready() {
  if (document.readyState !== "complete") await new Promise(done => addEventListener("load",done,{once:true}));
  await new Promise<void>(done => "requestIdleCallback" in window ? requestIdleCallback(() => done(),{timeout:1500}) : setTimeout(done,200));
}

async function fly() {
  await ready();
  const canvas = one<HTMLCanvasElement>("#flight");
  canvas.addEventListener("webglcontextlost",illustrate);
  const { takeOff } = await import("./flight");
  const flight: Flight = await takeOff(canvas,() => { root.dataset.flight = "live"; },illustrate);
  flight.watch(delivery.update);
  one("#barrel-roll").addEventListener("click", () => flight.roll());
  control(flight);
}

if (root.dataset.flight) {
  const manifest = one("#manifest"), formats = one("#formats");
  const couriers = new Map(demos.map(demo => [demo,courier(demo)]));
  const sections = all<HTMLAnchorElement>("[data-stop]").map(link => ({link,section:one(`#${link.dataset.stop}`)}));
  const locate = () => {
    const here = sections.findLast(({section}) => section.getBoundingClientRect().top < innerHeight*.55);
    for (const {link} of sections) link.toggleAttribute("data-current",link === here?.link);
  };
  addEventListener("scroll", locate, {passive:true});
  locate();

  // The animations run on their own clock, so scrolling always moves the page.
  let last = 0, played = 0, dwell = 0;
  const tick = (now: number) => {
    requestAnimationFrame(tick);
    const delta = Math.min(.05,(now-last)/1000), held = "held" in root.dataset;
    last = now;
    const view = covered(manifest);
    if (view === 0) played = 0;
    else if (played < 1 && (view > .55 || played > 0)) {
      played = held ? 1 : Math.min(1,played+delta/(1.9*active.querySelectorAll(".log li").length));
    }
    if (view > 0) couriers.get(active)!.deliver(played);
    if (covered(formats) > .5 && !held && !hovered) dwell += delta;
    if (dwell > 3.4) {
      dwell = 0;
      step = (step+1)%proofs.length;
      display();
    }
  };
  for (const button of choices) button.addEventListener("click", () => { played = .001; });
  requestAnimationFrame(tick);
  if ("film" in root.dataset) {
    control(clips(one("#clips")));
    root.dataset.flight = "live";
  } else fly().catch(error => {
    console.warn("The live flight is unavailable.",error);
    illustrate();
  });
} else {
  illustrate();
}
